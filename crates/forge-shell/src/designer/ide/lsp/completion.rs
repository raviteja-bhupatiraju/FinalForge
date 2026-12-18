//! Completion: requests, the companion server's join, typed characters and the entries shown.

use super::*;

impl Ide {
    pub fn lsp_complete(
        &mut self,
        app: &mut App,
        editor: ComponentId,
        pos: TextPos,
        trigger: Option<char>,
    ) {
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        if !std::mem::take(&mut self.lsp.completion_retrying) {
            self.lsp.completion_attempts = 0;
        }
        app[self.docs[i].editor].end_completion_pending();
        self.lsp.completion_again = Some((editor, pos, trigger));
        let path = self.docs[i].path.clone();
        self.flush_lsp_doc(app, &path);
        if super::super::rfm_edit::is_rfm(&path) {
            self.rfm_complete(app, editor);
            return;
        }
        if super::super::crates::is_manifest(&path) {
            if trigger.is_none() {
                self.crates_lookup(app, editor, true);
            }
            return;
        }
        // The other package manifests (package.json, pyproject.toml, go.mod, vcpkg.json, Conan).
        if self.pkg_complete(app, editor, trigger.is_none()) {
            return;
        }
        let anchor = app[self.docs[i].editor]
            .word_range_at(pos)
            .map(|r| r.start)
            .filter(|s| *s <= pos && s.line == pos.line)
            .unwrap_or(pos);
        // Nim: the names of modules on an import line come from the file system (nimsuggest has none),
        // and the `/` trigger asks nothing anywhere else.
        if self.lsp.lang == "nim" && path.extension().is_some_and(|e| e == "nim" || e == "nims") {
            let line = app[self.docs[i].editor].line_text(pos.line);
            let before: String = line.chars().take(pos.col).collect();
            match crate::lang::nim_import::import_context(&before) {
                Some(ctx) => {
                    self.show_nim_imports(app, &path, anchor, &ctx);
                    return;
                }
                None if trigger == Some('/') => return,
                None => {}
            }
        }
        // A web language's server says what triggers it (`<`, `"`, ...);
        // otherwise `:` only triggers as `::`.
        let web = crate::lang::web_install::is_web(self.lsp.lang);
        let zig = self.lsp.lang == "zig";
        let triggers_of = |c: &LspClient| -> Vec<String> {
            c.capabilities()
                .and_then(|k| k.completion_provider.as_ref())
                .and_then(|p| p.trigger_characters.clone())
                .unwrap_or_default()
        };
        let is_trigger =
            |list: &[String], ch: char| list.iter().any(|t| t.chars().eq(std::iter::once(ch)));
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let main_trigger = if web {
            trigger.filter(|ch| is_trigger(&triggers_of(c), *ch))
        } else if zig {
            trigger.filter(|ch| ZIG_TRIGGERS.contains(ch) && is_trigger(&triggers_of(c), *ch))
        } else {
            trigger.filter(|c| *c == '.' || *c == ':')
        };
        let id = c.completion(&path, cp(pos), main_trigger);
        self.lsp.completion_generation += 1;
        let generation = self.lsp.completion_generation;
        self.lsp.completion_parts = CompletionParts::default();
        // LSPDBG-15: the server is told the superseded lists are not wanted.
        let old: Vec<RequestId> = self
            .lsp
            .pending
            .iter()
            .filter(|(_, p)| matches!(p, Pending::Completion { .. }))
            .map(|(id, _)| *id)
            .collect();
        for o in &old {
            self.lsp.pending.remove(o);
        }
        if let Some(c) = self.client_for(&path) {
            for o in old {
                c.cancel(o);
            }
        }
        self.lsp.pending.insert(
            id,
            Pending::Completion {
                path: path.clone(),
                anchor,
                generation,
            },
        );
        app[self.docs[i].editor].begin_completion_pending();
        // The companion's (Emmet's abbreviations) join them.
        if let Some(c) = self.companion_for(&path) {
            let t = trigger.filter(|ch| is_trigger(&triggers_of(c), *ch));
            let id = c.completion(&path, cp(pos), t);
            if let Some(comp) = self.lsp.companion.as_mut() {
                let old: Vec<RequestId> = comp.pending.keys().copied().collect();
                for o in old {
                    comp.client.cancel(o);
                }
                comp.pending.clear();
                comp.pending.insert(id, (path, anchor, generation));
            }
        } else {
            self.lsp.completion_parts.companion = Some((Vec::new(), false));
        }
    }

    /// A request failed: its line stops being tinted.
    pub(super) fn end_completion_pending(&mut self, app: &mut App, path: &Path) {
        if let Some(i) = self.doc_index(path) {
            app[self.docs[i].editor].end_completion_pending();
        }
    }

    /// The list came back empty from a server that is still starting (zls): asks again in a moment,
    /// as long as nothing was typed and no list is showing, so the first `.` after the start is not lost.
    pub fn ask_completion_again(&mut self, app: &mut App, generation: u64) {
        self.lsp.completion_attempts += 1;
        let (sender, me) = (app.sender(), self.me());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.repeat_completion(app, generation));
            });
        });
    }

    pub fn repeat_completion(&mut self, app: &mut App, generation: u64) {
        if generation != self.lsp.completion_generation {
            return;
        }
        let Some((editor, pos, trigger)) = self.lsp.completion_again else {
            return;
        };
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        let e = &app[self.docs[i].editor];
        if e.caret() != pos || e.completion_visible() {
            return;
        }
        self.lsp.completion_retrying = true;
        self.lsp_complete(app, editor, pos, trigger);
    }

    /// Shows what the servers answered to the latest completion request
    /// so far (each answer shows the lot again).
    pub fn show_completion_parts(&mut self, app: &mut App, path: &Path, anchor: TextPos) {
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let mut entries = Vec::new();
        let mut incomplete = false;
        let parts = &self.lsp.completion_parts;
        for (e, inc) in [&parts.main, &parts.companion].into_iter().flatten() {
            entries.extend(e.iter().cloned());
            incomplete |= *inc;
        }
        let editor = self.docs[i].editor;
        if entries.is_empty() {
            // Nothing to show once every server has answered.
            if parts.main.is_some() && parts.companion.is_some() {
                app[editor].end_completion_pending();
            }
            return;
        }
        app[editor].set_completion_incomplete(incomplete);
        app[editor].show_completions(anchor, entries);
    }

    /// A character typed in an HTML file: after `>` or `/` the HTML
    /// server's closing tag, after `=` its quotes (`html/autoInsert`, as
    /// VS Code asks for them).
    /// Format on type: a character the server lists as a trigger (`documentOnTypeFormattingProvider`)
    /// was typed, so the server is asked for the edits that go with it (rust-analyzer: `=`, `.`, `>`, `{`, `(`).
    pub fn format_typed(&mut self, app: &mut App, editor: ComponentId, a: &CharTypedArgs) {
        if self.settings.features.get("editor.format_on_type") == Some("false") {
            return;
        }
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        let path = self.docs[i].path.clone();
        let ed = self.docs[i].editor;
        let (version, tab) = (app[ed].version(), app[ed].tab_width() as u32);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        if !c.is_ready() || !on_type_triggers(c.capabilities()).contains(&a.ch) {
            return;
        }
        // The server must have the text typed.
        self.flush_lsp_doc(app, &path);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.on_type_formatting(&path, cp(a.pos), a.ch, tab, true);
        self.lsp
            .pending
            .insert(id, Pending::FormatTyped { path, version });
    }

    pub fn char_typed(&mut self, app: &mut App, editor: ComponentId, a: CharTypedArgs) {
        self.format_typed(app, editor, &a);
        if self.lsp.lang != "html" {
            return;
        }
        let kind = match a.ch {
            '>' | '/' => "autoClose",
            '=' => "autoQuote",
            _ => return,
        };
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        let path = self.docs[i].path.clone();
        let ed = self.docs[i].editor;
        let version = app[ed].version();
        let Some(c) = self.client_for(&path) else {
            return;
        };
        if !c.is_ready() {
            return;
        }
        // The server must have the text typed.
        self.flush_lsp_doc(app, &path);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.html_auto_insert(&path, cp(a.pos), kind);
        self.lsp.pending.insert(
            id,
            Pending::AutoInsert {
                path,
                version,
                pos: a.pos,
                quote: kind == "autoQuote",
            },
        );
    }

    pub fn lsp_resolve(&mut self, _app: &mut App, editor: ComponentId, tag: usize) {
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        let path = self.docs[i].path.clone();
        let Some(item) = self.lsp.completion_items.get(tag).cloned() else {
            return;
        };
        if item.documentation.is_some() && item.additional_text_edits.is_some() {
            return;
        }
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.request::<req::ResolveCompletionItem>(item);
        self.lsp.pending.insert(id, Pending::Resolve { path, tag });
    }

    /// A completion was inserted: a function call gets its signature.
    pub fn after_completion(&mut self, app: &mut App, editor: ComponentId) {
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        if super::super::rfm_edit::is_rfm(&self.docs[i].path) {
            self.rfm_complete(app, editor);
            return;
        }
        let e = &app[self.docs[i].editor];
        let p = e.caret();
        let before: String = e.line_text(p.line).chars().take(p.col).collect();
        if before.trim_end().ends_with('(') {
            self.lsp_signature(app, editor, p);
        }
    }

    /// An LSP completion item as the editor shows it.
    /// The module names of a Nim import line, listed from the file system.
    pub fn show_nim_imports(
        &mut self,
        app: &mut App,
        path: &Path,
        anchor: TextPos,
        ctx: &crate::lang::nim_import::ImportContext,
    ) {
        let sources = crate::lang::nim_import::sources_for(path);
        let items: Vec<lt::CompletionItem> = crate::lang::nim_import::candidates(ctx, &sources)
            .into_iter()
            .map(|(name, from)| lt::CompletionItem {
                label: name,
                kind: Some(lt::CompletionItemKind::MODULE),
                detail: Some(from.to_string()),
                ..Default::default()
            })
            .collect();
        self.lsp.completion_generation += 1;
        self.lsp
            .pending
            .retain(|_, p| !matches!(p, Pending::Completion { .. }));
        self.lsp.completion_parts = CompletionParts::default();
        let entries: Vec<CompletionEntry> = items
            .iter()
            .enumerate()
            .map(|(tag, it)| self.completion_entry(path, tag, it))
            .collect();
        self.lsp.completion_items = items;
        self.lsp.completion_parts.main = Some((entries, false));
        self.show_completion_parts(app, path, anchor);
    }

    pub fn completion_entry(
        &self,
        path: &Path,
        tag: usize,
        it: &lt::CompletionItem,
    ) -> CompletionEntry {
        completion_entry_of(self.lsp.client.as_ref(), path, tag, it)
    }
}

/// A Rust form's component accessors (`self.Button1()`, generated by `ccl::form!` and named as the
/// designer names the components, so in `PascalCase`) go first in the list after `self.`: the form
/// derefs to the whole `App`, and rust-analyzer ranks that type's methods (`create`, `with_taken`,
/// ...) before them.  Another server's items, and Rust's own methods (`snake_case`), keep the
/// server's order.
pub fn component_first(path: &Path, it: &lt::CompletionItem) -> Option<String> {
    let rust = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rs"));
    let method = matches!(it.kind, Some(lt::CompletionItemKind::METHOD));
    let name = it.label.strip_suffix("()")?;
    (rust
        && method
        && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then(|| format!("0{name}"))
}

/// An LSP completion item as the editor shows it (ranges converted by
/// `c`, the server's client).
pub fn completion_entry_of(
    c: Option<&LspClient>,
    path: &Path,
    tag: usize,
    it: &lt::CompletionItem,
) -> CompletionEntry {
    {
        let range = |r: lt::Range| c.map(|c| tr(c.from_lsp_range(path, r)));
        let (insert_text, replace_range) = match &it.text_edit {
            Some(lt::CompletionTextEdit::Edit(e)) => (e.new_text.clone(), range(e.range)),
            Some(lt::CompletionTextEdit::InsertAndReplace(e)) => {
                (e.new_text.clone(), range(e.replace))
            }
            None => (
                it.insert_text.clone().unwrap_or_else(|| it.label.clone()),
                None,
            ),
        };
        // As VS Code lays it out: `labelDetails.detail` ("(…)") right after
        // the name, the description (the signature) right-aligned.
        let label_detail = it.label_details.as_ref().and_then(|d| d.detail.clone());
        let detail = it
            .label_details
            .as_ref()
            .and_then(|d| d.description.clone())
            .or_else(|| it.detail.clone());
        CompletionEntry {
            label: it.label.clone(),
            kind: CompletionEntryKind::from_lsp(it.kind.as_ref().map_or(1, kind_number)),
            detail,
            label_detail,
            documentation: it.documentation.as_ref().map(markup_text),
            insert_text,
            is_snippet: it.insert_text_format == Some(lt::InsertTextFormat::SNIPPET),
            replace_range,
            additional_edits: it
                .additional_text_edits
                .clone()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|e| Some((range(e.range)?, e.new_text)))
                .collect(),
            filter_text: it.filter_text.clone(),
            sort_text: component_first(path, it).or_else(|| it.sort_text.clone()),
            preselect: it.preselect == Some(true),
            deprecated: it.deprecated == Some(true)
                || it
                    .tags
                    .as_ref()
                    .is_some_and(|t| t.contains(&lt::CompletionItemTag::DEPRECATED)),
            tag,
        }
    }
}
