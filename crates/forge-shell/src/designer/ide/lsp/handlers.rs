//! The server's events and answers: dispatch of each response to what asked for it.

use super::*;

impl Ide {
    // ---- the server's answers ---------------------------------------------------------

    /// Drains the client's events (queued by its threads).
    pub fn lsp_poll(&mut self, app: &mut App) {
        self.lsp.poll_queued.store(false, Ordering::Release);
        self.companion_poll(app);
        let Some(c) = self.lsp.client.as_mut() else {
            return;
        };
        let events = c.poll();
        // A check publishes the diagnostics of many files at once: the
        // Problems pane is rebuilt once for the lot, not once per file.
        let mut problems = false;
        for ev in events {
            if let LspEvent::Diagnostics { path, .. } = &ev {
                problems = true;
                if !self.lsp.publishes(path) {
                    self.lsp.published.push(path.clone());
                }
            }
            self.lsp_event(app, ev);
        }
        if problems {
            self.show_problems(app);
        }
    }

    pub fn lsp_event(&mut self, app: &mut App, ev: LspEvent) {
        let was_quiescent = self.lsp.view.quiescent;
        self.lsp.view.apply(&ev, self.lsp.lang == "rust");
        match ev {
            LspEvent::Ready => {
                // A server that takes its settings from `workspace/didChangeConfiguration` (ocamllsp).
                if langs::by_id(self.lsp.lang)
                    .and_then(|l| l.server())
                    .is_some_and(|s| s.push_configuration())
                    && let Some(c) = self.lsp.client.as_mut()
                {
                    let settings = c.configuration().clone();
                    c.notify::<lsp_types::notification::DidChangeConfiguration>(
                        lt::DidChangeConfigurationParams { settings },
                    );
                }
                // Only rust-analyzer reports when it has loaded the
                // project (`experimental/serverStatus`); another server is
                // ready once initialized.
                self.update_lsp_status(app);
                let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
                for (i, p) in paths.iter().enumerate() {
                    self.schedule_refresh(p);
                    if langs::for_path(p).is_some_and(|l| l.id() == self.lsp.lang) {
                        self.set_completion_triggers(app, i);
                    }
                }
            }
            LspEvent::Status {
                health,
                quiescent,
                message,
            } => {
                let was = was_quiescent;
                if let Some(m) = message.filter(|_| health != "ok") {
                    self.set_status(
                        app,
                        format!(
                            "{}: {}",
                            self.lsp.server_name(),
                            m.lines().next().unwrap_or_default()
                        ),
                    );
                }
                // Before the workspace is loaded colors and hints come back
                // empty: ask again now.
                if quiescent && !was {
                    let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
                    for p in paths {
                        self.schedule_refresh(&p);
                    }
                }
                self.update_lsp_status(app);
            }
            LspEvent::Progress { .. } => {
                self.update_lsp_status(app);
            }
            LspEvent::Message { typ, text } => {
                // nimlangserver ignores the text typed while the project's nimsuggest starts: once it
                // says it is up, it is given the open files as they are now.
                if self.lsp.lang == "nim" && text.starts_with("Nimsuggest initialized") {
                    self.resend_open_texts(app);
                }
                if typ == lt::MessageType::ERROR || typ == lt::MessageType::WARNING {
                    let name = self.lsp.server_name();
                    let text = self
                        .lsp
                        .language()
                        .explain_server_failure(&text)
                        .unwrap_or(text);
                    if self.manifest_server_message(app, name, &text) {
                        // On its line in the manifest (and in Problems): no dialog.
                        self.add_output(app, format!("{name}: {text}"));
                    } else if is_background_noise(self.lsp.lang, &text) {
                        // Said again and again and meaning nothing to the user: in Output once, never in the status bar.
                        if first_time(&text) {
                            self.add_output(app, format!("{name}: {text} (harmless; shown once)"));
                        }
                    } else {
                        self.add_output(app, format!("{name}: {text}"));
                        self.set_status(
                            app,
                            format!("{name}: {}", text.lines().next().unwrap_or_default()),
                        );
                    }
                }
            }
            // Held back while a feature knows they are wrong; the server publishes them again afterwards.
            LspEvent::Diagnostics { .. } if self.lsp.hold_diagnostics => {}
            LspEvent::Diagnostics {
                path,
                version,
                mut diagnostics,
            } => {
                // A server need not publish again after an edit that changes no problem: those of an older text
                // are shown where they are now.
                if let Some(version) = version {
                    self.flush_lsp_doc(app, &path);
                    if let Some(c) = self.lsp.client.as_mut()
                        && !c.accept_published(&path, version, &mut diagnostics)
                    {
                        return;
                    }
                }
                // clangd reports clang-tidy's findings as hints (not in Problems by default): they are warnings.
                if self.lsp.lang == "cpp" {
                    for d in diagnostics.iter_mut().filter(|d| {
                        d.severity == Some(lt::DiagnosticSeverity::HINT)
                            && d.source.as_deref() == Some("clang-tidy")
                    }) {
                        d.severity = Some(lt::DiagnosticSeverity::WARNING);
                    }
                }
                // Converted once, here (a file that is not open is read from disk for it).
                let starts: Vec<TextPos> = self.lsp.client.as_ref().map_or_else(Vec::new, |c| {
                    diagnostics
                        .iter()
                        .map(|d| tp(c.from_lsp(&path, d.range.start)))
                        .collect()
                });
                let key = match self
                    .lsp
                    .diagnostics
                    .iter_mut()
                    .find(|(p, _)| workspace::same_path(p, &path))
                {
                    Some(e) => {
                        e.1 = diagnostics;
                        e.0.clone()
                    }
                    None => {
                        self.lsp.diagnostics.push((path.clone(), diagnostics));
                        path.clone()
                    }
                };
                self.lsp.diag_starts.insert(key, starts);
                self.lsp.diagnostics.retain(|(_, d)| !d.is_empty());
                let live: std::collections::HashSet<&PathBuf> =
                    self.lsp.diagnostics.iter().map(|(p, _)| p).collect();
                self.lsp.diag_starts.retain(|p, _| live.contains(p));
                for i in self.doc_tabs_of(&path) {
                    self.apply_diagnostics(app, i);
                }
                // The Problems pane: once per poll (`lsp_poll`).
            }
            LspEvent::ApplyEdit { id, params } => {
                let applied = self.apply_workspace_edit(app, &params.edit);
                if let Some(c) = self.lsp.client.as_mut() {
                    let r = lt::ApplyWorkspaceEditResponse {
                        applied,
                        failure_reason: (!applied).then(|| "document changed".to_string()),
                        failed_change: None,
                    };
                    c.reply(id, serde_json::to_value(r).unwrap_or_default());
                }
            }
            LspEvent::Refresh { .. } => {
                let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
                for p in paths {
                    self.schedule_refresh(&p);
                }
            }
            LspEvent::Exited(reason) => {
                self.lsp.client = None;
                self.lsp.pending.clear();
                self.lsp.decorated.clear();
                let name = self.lsp.server_name();
                self.add_output(app, format!("{name} stopped: {reason}"));
                // The HLS wrapper says why it cannot serve the project (no HLS for its GHC...): say what to do.
                if let Some(help) = self.lsp.language().explain_server_failure(&reason) {
                    self.add_output(app, help.clone());
                    self.set_status(app, help);
                    self.drop_stale_diagnostics(app);
                    self.lsp.view.stopped = Some(crate::lsp::Stopped::Crashed);
                    let text = self.lsp.view.text(name, Instant::now());
                    self.set_lsp_status(app, text);
                    return;
                }
                // rustup's proxy that started but could not run: say what is wrong, do not restart it.
                if self.lsp.language().id() == "rust"
                    && let Some(problem) = crate::lsp::rust_analyzer_path()
                        .and_then(|p| crate::designer::toolchain::analyzer_problem(&p))
                {
                    self.drop_stale_diagnostics(app);
                    self.toolchain_problem(app, problem);
                    return;
                }
                let again = may_restart(&mut self.lsp.crashes);
                let root = self.lsp.root.clone().filter(|r| r.is_dir());
                match root {
                    Some(r) if again => {
                        self.add_output(app, format!("Restarting {name}..."));
                        self.start_server(app, &r);
                    }
                    _ => {
                        self.drop_stale_diagnostics(app);
                        self.lsp.view.stopped = Some(crate::lsp::Stopped::Crashed);
                        let text = self.lsp.view.text(name, Instant::now());
                        self.set_lsp_status(app, text);
                        self.set_status(app, format!("{name} stopped (see the Output pane); click its panel in the status bar, or Run > Restart, starts it again."));
                    }
                }
            }
            LspEvent::Response { id, result, .. } => {
                let Some(p) = self.lsp.pending.remove(&id) else {
                    return;
                };
                match result {
                    Ok(v) => self.lsp_response(app, p, v),
                    Err(e) if matches!(p, Pending::Reply(_)) => {
                        if let Pending::Reply(f) = p {
                            f(self, app, Err(e.message));
                        }
                    }
                    // Asked before the server was ready (just started): once it is, the request is made again.
                    Err(e)
                        if e.code == NOT_READY
                            && matches!(p, Pending::Completion { .. })
                            && self.lsp.completion_attempts < 40 =>
                    {
                        if let Pending::Completion { generation, .. } = p {
                            self.ask_completion_again(app, generation);
                        }
                    }
                    Err(e) => {
                        if let Pending::Completion { path, .. } = &p {
                            self.end_completion_pending(app, path);
                        }
                        // Not answered (a server without semantic colors never will): asked again on scrolling.
                        if let Pending::Semantic { path, .. } = &p
                            && e.code != METHOD_NOT_FOUND
                        {
                            self.lsp.decorated.retain(|(d, _)| d != path);
                        }
                        // A request computed against an older text: ask again
                        // for what is shown continuously.
                        if e.code == CONTENT_MODIFIED {
                            if let Pending::Semantic { path, .. }
                            | Pending::Inlay { path, .. }
                            | Pending::PulledDiagnostics { path, .. } = &p
                            {
                                let path = path.clone();
                                self.schedule_refresh(&path);
                            }
                        } else if matches!(
                            p,
                            Pending::Rename { .. }
                                | Pending::PrepareRename { .. }
                                | Pending::Format { .. }
                                | Pending::CodeActions
                        ) {
                            self.set_status(app, e.message);
                        }
                    }
                }
            }
        }
    }

    /// The version of `path`'s text the server was sent last (`None`: not open there).
    pub(super) fn sent_version(&self, path: &Path) -> Option<i32> {
        self.lsp.client.as_ref()?.version(path)
    }

    pub fn lsp_response(&mut self, app: &mut App, pending: Pending, v: serde_json::Value) {
        match pending {
            Pending::Completion {
                path,
                anchor,
                generation,
            } => {
                if generation != self.lsp.completion_generation {
                    return;
                }
                let (items, incomplete) = match LspClient::parse::<req::Completion>(v) {
                    Ok(Some(lt::CompletionResponse::Array(a))) => (a, false),
                    Ok(Some(lt::CompletionResponse::List(l))) => (l.items, l.is_incomplete),
                    _ => (Vec::new(), false),
                };
                if items.is_empty() && self.lsp.lang == "zig" && self.lsp.completion_attempts < 6 {
                    self.ask_completion_again(app, generation);
                    return;
                }
                let entries: Vec<CompletionEntry> = items
                    .iter()
                    .enumerate()
                    .map(|(tag, it)| self.completion_entry(&path, tag, it))
                    .collect();
                self.lsp.completion_items = items;
                self.lsp.completion_parts.main = Some((entries, incomplete));
                self.show_completion_parts(app, &path, anchor);
            }
            Pending::AutoInsert {
                path,
                version,
                pos,
                quote,
            } => {
                let Some(snippet) = v.as_str().filter(|s| !s.is_empty()) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                // Only if nothing was typed meanwhile.
                let e = &app[editor];
                if e.version() != version || e.caret() != pos || e.cursor_count() != 1 {
                    return;
                }
                let snippet = snippet.to_string();
                app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
                    ed.insert_snippet(app, &snippet)
                });
                // Between the quotes: the attribute's values, as VS Code
                // offers them.
                if quote {
                    let caret = app[editor].caret();
                    self.lsp_complete(app, editor.id(), caret, None);
                }
            }
            Pending::LinkedEditing { path, version } => {
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let ranges: Vec<lt::Range> = v
                    .get("ranges")
                    .and_then(|r| serde_json::from_value(r.clone()).ok())
                    .unwrap_or_default();
                let ranges: Vec<TextRange> = ranges
                    .into_iter()
                    .map(|r| tr(c.from_lsp_range(&path, r)))
                    .collect();
                app[editor].set_linked_ranges(version, ranges);
            }
            Pending::Links { origin, toggle } => {
                if !self.navigation_response_current(app, &origin) {
                    return;
                }
                let path = &origin.path;
                let pos = origin.pos;
                let links: Vec<lt::DocumentLink> = serde_json::from_value(v).unwrap_or_default();
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let target = links
                    .into_iter()
                    .find(|l| {
                        let r = tr(c.from_lsp_range(path, l.range));
                        r.start <= pos && pos <= r.end
                    })
                    .and_then(|l| l.target);
                match target {
                    Some(t) => self.open_link(app, &t),
                    // No link there: the definition (a CSS class, ...).
                    None => {
                        if let Some(c) = self.client_for(path) {
                            let id = c.goto_definition(path, cp(pos));
                            self.lsp
                                .pending
                                .insert(id, Pending::Definition { origin, toggle });
                        }
                    }
                }
            }
            Pending::Colors { path, version } => {
                let colors: Vec<lt::ColorInformation> =
                    serde_json::from_value(v).unwrap_or_default();
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                if app[editor].version() != version {
                    return;
                }
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let byte = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
                let ghost: Vec<GhostText> = colors
                    .into_iter()
                    .map(|ci| {
                        let r = tr(c.from_lsp_range(&path, ci.range));
                        let color = ccl::types::Color::Rgb(
                            byte(ci.color.red),
                            byte(ci.color.green),
                            byte(ci.color.blue),
                        );
                        GhostText {
                            line: r.start.line,
                            text: "\u{25A0} ".into(),
                            color: Some(color),
                            italic: false,
                            col: Some(r.start.col),
                        }
                    })
                    .collect();
                if ghost.is_empty() {
                    app[editor].clear_decorations(COLORS_LAYER);
                } else {
                    app[editor].set_decorations(
                        COLORS_LAYER,
                        Decorations {
                            ghost,
                            ..Default::default()
                        },
                    );
                }
            }
            Pending::SelectionRange {
                path,
                version,
                from,
            } => {
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                if app[editor].version() != version {
                    return;
                }
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                // The chain from the innermost range out.
                let mut ranges = Vec::new();
                let mut node = v.as_array().and_then(|a| a.first()).cloned();
                while let Some(n) = node {
                    if let Some(r) = n
                        .get("range")
                        .and_then(|r| serde_json::from_value::<lt::Range>(r.clone()).ok())
                    {
                        ranges.push(tr(c.from_lsp_range(&path, r)));
                    }
                    node = n.get("parent").cloned();
                }
                let Some(next) = ranges
                    .into_iter()
                    .find(|r| r.start <= from.start && from.end <= r.end && *r != from)
                else {
                    // The server has no larger range: the syntax tree may.
                    app[editor].expand_selection_syntax(false);
                    return;
                };
                self.lsp.expand_stack.push(from);
                self.lsp.expanded = Some((path, next));
                app[editor].select(next.start, next.end);
            }
            Pending::Resolve { path, tag } => {
                let Ok(item) = LspClient::parse::<req::ResolveCompletionItem>(v) else {
                    return;
                };
                let entry = self.completion_entry(&path, tag, &item);
                if let Some(slot) = self.lsp.completion_items.get_mut(tag) {
                    *slot = item;
                }
                if let Some(i) = self.doc_index(&path) {
                    let editor = self.docs[i].editor;
                    app[editor].update_completion_entry(
                        tag,
                        entry.detail,
                        entry.documentation,
                        entry.additional_edits,
                    );
                }
            }
            Pending::Hover { origin } => {
                self.hover_response(app, origin, v);
            }
            Pending::Signature { origin } => {
                self.signature_response(app, origin, v);
            }
            Pending::Definition { origin, toggle } => {
                if !self.navigation_response_current(app, &origin) {
                    return;
                }
                let Ok(resp) = LspClient::parse::<req::GotoDefinition>(v) else {
                    return;
                };
                let locations = self.locations(resp.map(definition_locations).unwrap_or_default());
                match locations.first().cloned() {
                    Some((path, pos)) => {
                        self.open_file(app, &path, Some(pos));
                        if locations.len() > 1 {
                            self.set_status(
                                app,
                                format!("{} definitions; showing the first.", locations.len()),
                            );
                        }
                    }
                    None if toggle => self.show_design_page(app),
                    None => self.set_status(app, "No definition found."),
                }
            }
            Pending::Implementation => {
                let Ok(resp) = LspClient::parse::<req::GotoImplementation>(v) else {
                    return;
                };
                let locations = self.locations(resp.map(definition_locations).unwrap_or_default());
                match locations.len() {
                    0 => self.set_status(app, "No implementations found."),
                    1 => {
                        let (path, pos) = locations[0].clone();
                        self.open_file(app, &path, Some(pos));
                    }
                    n => self.show_locations(app, &format!("{n} implementations"), locations),
                }
            }
            Pending::References { word } => {
                let Ok(refs) = LspClient::parse::<req::References>(v) else {
                    return;
                };
                let locations = self.locations(refs.unwrap_or_default());
                // The References tree (the navigation feature), else the
                // Search Results list.
                if !self.show_references_tree(app, &word, &locations) {
                    let title = format!("references to {word}");
                    self.show_locations(app, &title, locations);
                }
            }
            Pending::Highlights { path, version } => {
                let Ok(h) = LspClient::parse::<req::DocumentHighlightRequest>(v) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                if app[editor].version() != version {
                    return;
                }
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let spans: Vec<(TextRange, HighlightKind)> = h
                    .unwrap_or_default()
                    .into_iter()
                    .map(|h| {
                        let kind = match h.kind {
                            Some(lt::DocumentHighlightKind::READ) => HighlightKind::Read,
                            Some(lt::DocumentHighlightKind::WRITE) => HighlightKind::Write,
                            _ => HighlightKind::Text,
                        };
                        (tr(c.from_lsp_range(&path, h.range)), kind)
                    })
                    .collect();
                app[editor].set_highlights(spans);
            }
            Pending::Semantic { path, version } => {
                let tokens = match LspClient::parse::<req::SemanticTokensFullRequest>(v) {
                    Ok(Some(lt::SemanticTokensResult::Tokens(t))) => Some(t),
                    _ => None,
                };
                // None yet (the server still loads the project): asked again on scrolling.
                if tokens.as_ref().is_none_or(|t| t.data.is_empty()) {
                    self.lsp.decorated.retain(|(d, _)| *d != path);
                }
                let Some(tokens) = tokens else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let decoded = c.decode_semantic_tokens(&path, &tokens);
                if self.ownership_view_on() {
                    self.borrow_capture_tokens(&path, &decoded);
                }
                let semantic_on = self.settings.features.get("editor.semantic") != Some("false");
                // A file has few combinations of type and modifiers: each is looked up by name once.
                let mut looks = HashMap::new();
                let spans: Vec<SemanticSpan> = decoded
                    .tokens
                    .iter()
                    .filter_map(|t| {
                        if !semantic_on {
                            return None;
                        }
                        let (kind, underline) =
                            *looks.entry((t.token_type, t.modifiers)).or_insert_with(|| {
                                let modifiers = decoded.modifier_names(t);
                                (
                                    ccl::extra::token_kind_for_semantic(
                                        &decoded.type_name(t),
                                        &modifiers,
                                    ),
                                    ccl::extra::semantic_is_mutable(&modifiers),
                                )
                            });
                        Some(SemanticSpan {
                            line: t.line as usize,
                            start: t.start_col as usize,
                            len: t.len as usize,
                            kind: kind?,
                            underline,
                        })
                    })
                    .collect();
                app[editor].set_semantic_tokens(version, spans);
            }
            Pending::Inlay { path, version } => {
                let Ok(hints) = LspClient::parse::<req::InlayHintRequest>(v) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let (types, params) = (
                    self.settings.features.get("editor.inlay_types") != Some("false"),
                    self.settings.features.get("editor.inlay_params") != Some("false"),
                );
                let hints = hints.unwrap_or_default();
                let type_hints: Vec<(TextPos, String)> = if self.ownership_view_on() {
                    hints
                        .iter()
                        .filter(|h| h.kind == Some(lt::InlayHintKind::TYPE))
                        .map(|h| {
                            let label = match &h.label {
                                lt::InlayHintLabel::String(s) => s.clone(),
                                lt::InlayHintLabel::LabelParts(parts) => {
                                    parts.iter().map(|p| p.value.as_str()).collect()
                                }
                            };
                            (tp(c.from_lsp(&path, h.position)), label)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let hints: Vec<InlayHint> = hints
                    .into_iter()
                    .filter(|h| match h.kind {
                        Some(lt::InlayHintKind::TYPE) => types,
                        Some(lt::InlayHintKind::PARAMETER) => params,
                        _ => true,
                    })
                    .map(|h| InlayHint {
                        pos: tp(c.from_lsp(&path, h.position)),
                        label: match h.label {
                            lt::InlayHintLabel::String(s) => s,
                            lt::InlayHintLabel::LabelParts(parts) => {
                                parts.into_iter().map(|p| p.value).collect()
                            }
                        },
                        padding_left: h.padding_left.unwrap_or(false),
                        padding_right: h.padding_right.unwrap_or(false),
                    })
                    .collect();
                app[editor].set_inlay_hints(version, hints);
                // An empty set too: it replaces hints that are gone.
                self.borrow_capture_type_hints(&path, type_hints);
            }
            // Asked for before the server published the file's own: those are the complete set.
            Pending::PulledDiagnostics { path, .. } if self.lsp.publishes(&path) => {}
            Pending::PulledDiagnostics { path, version } => {
                if let Some(mut diagnostics) = crate::lsp::parse_pulled_diagnostics(&v) {
                    self.flush_lsp_doc(app, &path);
                    if let (Some(c), Some(version)) = (self.lsp.client.as_ref(), version) {
                        c.move_to_current(&path, version, &mut diagnostics);
                    }
                    self.lsp_event(
                        app,
                        LspEvent::Diagnostics {
                            path,
                            version: None,
                            diagnostics,
                        },
                    );
                    self.show_problems(app);
                }
            }
            Pending::Folding { path } => {
                let Ok(ranges) = LspClient::parse::<req::FoldingRangeRequest>(v) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                let ranges: Vec<(usize, usize)> = ranges
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| r.end_line > r.start_line)
                    .map(|r| (r.start_line as usize, r.end_line as usize))
                    .collect();
                if !ranges.is_empty() {
                    app[editor].set_folding_ranges(ranges);
                }
            }
            Pending::Format { path, version } => {
                let Ok(edits) = LspClient::parse::<req::Formatting>(v) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                if app[editor].version() != version {
                    self.set_status(app, "The file changed while formatting; format again.");
                    return;
                }
                let edits = edits.unwrap_or_default();
                if edits.is_empty() {
                    self.set_status(app, "Already formatted.");
                    return;
                }
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let edits: Vec<(TextRange, String)> = edits
                    .into_iter()
                    .map(|e| (tr(c.from_lsp_range(&path, e.range)), e.new_text))
                    .collect();
                app.with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.apply_edits(app, &edits));
                self.set_status(app, "Formatted.");
            }
            Pending::FormatTyped { path, version } => {
                let Ok(edits) = LspClient::parse::<req::OnTypeFormatting>(v) else {
                    return;
                };
                let Some(i) = self.doc_index(&path) else {
                    return;
                };
                let editor = self.docs[i].editor;
                // More was typed meanwhile: the edits are for an older text.
                let edits = edits.unwrap_or_default();
                if app[editor].version() != version || edits.is_empty() {
                    return;
                }
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                let edits: Vec<(TextRange, String)> = edits
                    .into_iter()
                    .map(|e| (tr(c.from_lsp_range(&path, e.range)), e.new_text))
                    .collect();
                app.with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.apply_edits(app, &edits));
            }
            Pending::PrepareRename { path, pos, word } => {
                let Ok(resp) = LspClient::parse::<req::PrepareRenameRequest>(v) else {
                    return;
                };
                let name = match resp {
                    None => {
                        self.set_status(app, "This symbol cannot be renamed.");
                        return;
                    }
                    Some(lt::PrepareRenameResponse::RangeWithPlaceholder {
                        placeholder, ..
                    }) => placeholder,
                    Some(_) => word,
                };
                let Some(new) =
                    input_dialog(app, "Rename Symbol", &format!("Rename {name} to:"), &name)
                else {
                    return;
                };
                let new = new.trim().to_string();
                if new.is_empty() || new == name {
                    return;
                }
                let Some(c) = self.client_for(&path) else {
                    return;
                };
                let id = c.rename(&path, cp(pos), &new);
                let versions = self.doc_versions(app);
                self.lsp.pending.insert(id, Pending::Rename { versions });
            }
            Pending::Rename { versions } => {
                let Ok(Some(edit)) = LspClient::parse::<req::Rename>(v) else {
                    return;
                };
                if self.edit_is_stale(app, &versions, &edit) {
                    self.set_status(
                        app,
                        "The text changed while the server worked: nothing was changed. Run the rename again.",
                    );
                    return;
                }
                // A rename that reaches several files is shown first, as VS Code's refactor preview.
                if let Some(text) = rename_preview_text(&edit)
                    && app.message_dlg(
                        "Rename",
                        &text,
                        MsgDlgType::Confirmation,
                        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                    ) != ModalResult::Yes
                {
                    self.set_status(app, "Rename canceled: nothing was changed.");
                    return;
                }
                if self.apply_workspace_edit(app, &edit) {
                    self.set_status(
                        app,
                        "Renamed. The changed files are open and unsaved (Shift+Ctrl+S saves all).",
                    );
                }
            }
            Pending::CodeActions => {
                let Ok(actions) = LspClient::parse::<req::CodeActionRequest>(v) else {
                    return;
                };
                self.show_quick_fixes(app, actions.unwrap_or_default());
            }
            Pending::LightBulb {
                path,
                line,
                version,
            } => {
                let Ok(actions) = LspClient::parse::<req::CodeActionRequest>(v) else {
                    return;
                };
                let still = self.doc_index(&path).is_some_and(|i| {
                    app[self.docs[i].editor].version() == version
                        && app[self.docs[i].editor].caret().line == line
                });
                if still {
                    let offered =
                        actions.is_some_and(|a| !a.is_empty()) || self.has_local_actions(app);
                    self.show_light_bulb(app, &path, offered.then_some(line));
                }
            }
            Pending::ResolveAction { versions } => {
                let Ok(action) = LspClient::parse::<req::CodeActionResolveRequest>(v) else {
                    return;
                };
                if action
                    .edit
                    .as_ref()
                    .is_some_and(|edit| self.edit_is_stale(app, &versions, edit))
                {
                    self.set_status(
                        app,
                        "The text changed while the server worked: nothing was changed. Run the quick fix again.",
                    );
                    return;
                }
                self.run_code_action(app, lt::CodeActionOrCommand::CodeAction(action));
            }
            Pending::DocumentSymbols { path } => {
                let Ok(Some(resp)) = LspClient::parse::<req::DocumentSymbolRequest>(v) else {
                    return;
                };
                let mut rows: Vec<(String, TextPos)> = Vec::new();
                let Some(c) = self.lsp.client.as_ref() else {
                    return;
                };
                match resp {
                    lt::DocumentSymbolResponse::Flat(f) => {
                        for s in f {
                            rows.push((
                                format!("{} {}", symbol_kind_name(s.kind), s.name),
                                tp(c.from_lsp(&path, s.location.range.start)),
                            ));
                        }
                    }
                    lt::DocumentSymbolResponse::Nested(n) => {
                        fn walk(
                            c: &LspClient,
                            path: &Path,
                            syms: &[lt::DocumentSymbol],
                            depth: usize,
                            rows: &mut Vec<(String, TextPos)>,
                        ) {
                            for s in syms {
                                rows.push((
                                    format!(
                                        "{}{} {}",
                                        "  ".repeat(depth),
                                        symbol_kind_name(s.kind),
                                        s.name
                                    ),
                                    tp(c.from_lsp(path, s.selection_range.start)),
                                ));
                                walk(
                                    c,
                                    path,
                                    s.children.as_deref().unwrap_or_default(),
                                    depth + 1,
                                    rows,
                                );
                            }
                        }
                        walk(c, &path, &n, 0, &mut rows);
                    }
                }
                let names: Vec<String> = rows.iter().map(|(n, _)| n.clone()).collect();
                if let Some(k) = quick_pick_dialog(
                    app,
                    "Go to Symbol in File",
                    "Type a symbol name",
                    names,
                    false,
                ) {
                    self.open_file(app, &path, Some(rows[k].1));
                }
            }
            Pending::WorkspaceSymbols => {
                let Ok(Some(resp)) = LspClient::parse::<req::WorkspaceSymbolRequest>(v) else {
                    return;
                };
                let mut rows: Vec<(String, lt::Location)> = Vec::new();
                match resp {
                    lt::WorkspaceSymbolResponse::Flat(f) => {
                        for s in f {
                            rows.push((
                                format!(
                                    "{} {}  {}",
                                    symbol_kind_name(s.kind),
                                    s.name,
                                    s.container_name.unwrap_or_default()
                                ),
                                s.location,
                            ));
                        }
                    }
                    lt::WorkspaceSymbolResponse::Nested(n) => {
                        for s in n {
                            if let lt::OneOf::Left(loc) = s.location {
                                rows.push((
                                    format!(
                                        "{} {}  {}",
                                        symbol_kind_name(s.kind),
                                        s.name,
                                        s.container_name.unwrap_or_default()
                                    ),
                                    loc,
                                ));
                            }
                        }
                    }
                }
                if rows.is_empty() {
                    self.set_status(app, "No symbols found.");
                    return;
                }
                let names: Vec<String> = rows.iter().map(|(n, _)| n.clone()).collect();
                if let Some(k) = quick_pick_dialog(
                    app,
                    "Go to Symbol in Workspace",
                    "Narrow the list",
                    names,
                    false,
                ) {
                    let loc = self.locations(vec![rows[k].1.clone()]);
                    if let Some((path, pos)) = loc.first().cloned() {
                        self.open_file(app, &path, Some(pos));
                    }
                }
            }
            Pending::Uml(r) => self.uml_lsp_response(app, r, v),
            Pending::Reply(f) => f(self, app, Ok(v)),
            Pending::Other => {}
        }
    }

    // ---- the companion server ----------------------------------------------------------

    /// The companion server `name` ended by itself: it comes back as the main server does, while that one runs.
    fn restart_companion(&mut self, app: &mut App, name: &str) {
        if !self.lsp.is_running() {
            return;
        }
        let Some(root) = self.lsp.root.clone().filter(|r| r.is_dir()) else {
            return;
        };
        if !may_restart(&mut self.lsp.companion_crashes) {
            self.add_output(
                app,
                format!(
                    "{name} stopped too often; it stays off until the language server is restarted."
                ),
            );
            return;
        }
        self.add_output(app, format!("Restarting {name}..."));
        self.start_companion(app, &root);
        for i in 0..self.docs.len() {
            let path = self.docs[i].path.clone();
            // Files the main server was not given (too large) are not the companion's either.
            if self.sent_version(&path).is_some() {
                let text = app[self.docs[i].editor].text();
                self.announce_to_companion(&path, &text);
            }
        }
    }

    /// Drains the companion server's events: its completions join the
    /// main server's.
    pub fn companion_poll(&mut self, app: &mut App) {
        let Some(comp) = self.lsp.companion.as_mut() else {
            return;
        };
        comp.poll_queued.store(false, Ordering::Release);
        let events = comp.client.poll();
        for ev in events {
            match ev {
                LspEvent::Ready => {
                    for i in 0..self.docs.len() {
                        if langs::for_path(&self.docs[i].path)
                            .is_some_and(|l| l.id() == self.lsp.lang)
                        {
                            self.set_completion_triggers(app, i);
                        }
                    }
                }
                LspEvent::Response { id, result, .. } => {
                    let Some(comp) = self.lsp.companion.as_mut() else {
                        return;
                    };
                    let Some((path, anchor, generation)) = comp.pending.remove(&id) else {
                        continue;
                    };
                    if generation != self.lsp.completion_generation {
                        continue;
                    }
                    let (items, incomplete) =
                        match result.ok().map(LspClient::parse::<req::Completion>) {
                            Some(Ok(Some(lt::CompletionResponse::Array(a)))) => (a, false),
                            Some(Ok(Some(lt::CompletionResponse::List(l)))) => {
                                (l.items, l.is_incomplete)
                            }
                            _ => (Vec::new(), false),
                        };
                    let entries: Vec<CompletionEntry> = items
                        .iter()
                        .enumerate()
                        .map(|(k, it)| {
                            completion_entry_of(Some(&comp.client), &path, COMPANION_TAG + k, it)
                        })
                        .collect();
                    self.lsp.completion_parts.companion = Some((entries, incomplete));
                    self.show_completion_parts(app, &path, anchor);
                }
                LspEvent::Exited(reason) => {
                    let name = comp_name(&self.lsp.companion);
                    self.lsp.companion = None;
                    self.add_output(app, format!("{name} stopped: {reason}"));
                    self.restart_companion(app, name);
                    return;
                }
                _ => {}
            }
        }
    }
}

/// Notes a crash now; whether the server may come back (like VS Code: a few times, not in a loop).
fn may_restart(crashes: &mut Vec<Instant>) -> bool {
    let now = Instant::now();
    crashes.retain(|t| now.duration_since(*t) < Duration::from_secs(180));
    crashes.push(now);
    crashes.len() <= 3
}

/// Messages a language server repeats that are of no use to the user.  ocamllsp polls for a running `dune build
/// --watch` (its RPC registry) and complains, every time, when there is none (or the registry cannot be read).
pub fn is_background_noise(lang: &str, text: &str) -> bool {
    lang == "ocaml" && text.contains("failed to poll dune registry")
}

/// Whether `text` was not seen before in this session.
pub fn first_time(text: &str) -> bool {
    thread_local! {
        static SEEN: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
    }
    SEEN.with(|s| s.borrow_mut().insert(text.to_string()))
}

#[cfg(test)]
mod noise_tests {
    use super::*;

    #[test]
    fn the_dune_registry_poll_warning_is_noise_and_other_messages_are_not() {
        assert!(is_background_noise("ocaml", "failed to poll dune registry"));
        assert!(is_background_noise(
            "ocaml",
            "Warning: failed to poll dune registry: no such file"
        ));
        assert!(
            !is_background_noise("rust", "failed to poll dune registry"),
            "only OCaml's server says it"
        );
        assert!(!is_background_noise(
            "ocaml",
            "cannot find the project root"
        ));
        assert!(first_time("x registry 1"));
        assert!(!first_time("x registry 1"), "the second time is not news");
    }
}
