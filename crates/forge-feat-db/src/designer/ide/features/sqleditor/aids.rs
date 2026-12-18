//! What the SQL editor adds to the code editor: completion from the
//! connection's schema, error marks and quick fixes, formatting, the
//! query history list, snippets, and the question to the assistant.

use super::*;
pub use crate::designer::sql_assist::{entry_kind, hover_markdown, signature_label};
use crate::sqltools::dialect;
use crate::sqltools::format::{self, FormatOptions};
use crate::sqltools::lexer::{TokenKind, tokenize};
use crate::sqltools::usages::{self, Definition};

/// What the completion remembers between requests: the names chosen lately (they rank higher),
/// the labels of the list shown (to know what was chosen) and when each schema was read.
#[derive(Default)]
pub(super) struct AidState {
    recent: Vec<String>,
    shown: Vec<String>,
    schema_at: HashMap<usize, Instant>,
    /// A statement that changes the schema ran: read it again at the next idle moment.
    dirty: bool,
}

impl AidState {
    /// A statement ran: a CREATE, ALTER, DROP or RENAME makes the schema stale.
    pub(super) fn note_statement(&mut self, sql: &str) {
        let first = sql
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if matches!(
            first.as_str(),
            "CREATE" | "ALTER" | "DROP" | "RENAME" | "TRUNCATE" | "COMMENT"
        ) {
            self.dirty = true;
        }
    }

    /// Puts `label` first among the recent names.
    pub(super) fn chose(&mut self, label: &str) {
        self.recent.retain(|r| r != label);
        self.recent.insert(0, label.to_string());
        self.recent.truncate(200);
    }

    /// The sort key for `key` (which starts with its group and match class): names chosen lately first within the class.
    pub(super) fn ranked(&self, label: &str, key: &str) -> String {
        let (class, rest) = key.split_at(key.len().min(2));
        match self.recent.iter().position(|r| r == label) {
            Some(i) => format!("{class}0{:03}{rest}", i.min(999)),
            None => format!("{class}1{rest}"),
        }
    }
}

/// `text` with the keywords in upper case (names, strings and comments as written).
pub fn uppercase_keywords_of(text: &str, d: Dialect) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for t in tokenize(text, d) {
        if t.kind == TokenKind::Word && dialect::is_keyword(t.text(text)) {
            out.push_str(&text[last..t.start]);
            out.push_str(&t.text(text).to_ascii_uppercase());
            last = t.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

impl SqlEditorFeature {
    /// Wires a `.sql` tab's completion to the schema.
    pub(super) fn hook_editor(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        _path: &Path,
        editor: Handle<ccl::extra::CodeEdit>,
    ) {
        if self.hooked.contains(&editor.id()) {
            return;
        }
        self.hooked.push(editor.id());
        let me = ide.component_id();
        app[editor].set_completion_triggers(vec!['.']);
        app[editor].set_completion_keep_order(true);
        app[editor].on_completion_accepted.set(move |app, _, tag| {
            let tag = *tag;
            app.defer_until_back(editor.id(), move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, _, _| {
                    if let Some(l) = f.aids.shown.get(tag).cloned() {
                        f.aids.chose(&l);
                    }
                });
            });
        });
        // As you type: the list opens when a word begins or a table name is due.
        let accepted = std::rc::Rc::new(std::cell::Cell::new(false));
        {
            let accepted = accepted.clone();
            app[editor]
                .on_completion_accepted
                .add(move |_, _, _| accepted.set(true));
        }
        app[editor].on_change.add(move |app, _, _| {
            let accepted = accepted.clone();
            app.defer_until_back(editor.id(), move |app| {
                if accepted.replace(false) || app.screen.focused != Some(editor.id()) {
                    return;
                }
                let text = app[editor].text();
                let pos = app[editor].caret();
                let off = crate::sqlrun::split::offset_of(&text, pos.line, pos.col);
                if crate::designer::sql_assist::opens_by_itself(&text, off) {
                    features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                        f.complete(ide, app, editor, pos)
                    });
                }
            });
        });
        // `(` and `,`: the parameters of the function being called.
        app[editor].on_signature_request.set(move |app, _, a| {
            let pos = a.pos;
            app.defer_until_back(editor.id(), move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.signature(ide, app, editor, pos)
                });
            });
        });
        // The mouse resting on a name: what it is.
        app[editor].on_hover_request.set(move |app, _, pos| {
            let pos = *pos;
            app.defer_until_back(editor.id(), move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.hover(ide, app, editor, pos)
                });
            });
        });
        // The editor is out of the registry while its own events run: the work comes after.
        app[editor].on_completion_request.set(move |app, _, a| {
            let pos = a.pos;
            app.defer_until_back(editor.id(), move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.complete(ide, app, editor, pos)
                });
            });
        });
        // Ctrl+Click / F12: where a table, column, alias or WITH name is defined.
        app[editor].on_definition_request.set(move |app, _, pos| {
            let pos = *pos;
            app.defer_until_back(editor.id(), move |app| {
                features::with_feature::<SqlEditorFeature, _>(app, me, |f, ide, app| {
                    f.go_to_definition(ide, app, editor, pos)
                });
            });
        });
    }

    fn catalog_session(&self, ide: &Ide, app: &App, editor: ComponentId) -> Option<usize> {
        let d = ide.docs.iter().position(|d| d.editor.id() == editor)?;
        let _ = app;
        self.sessions
            .iter()
            .position(|s| crate::designer::workspace::same_path(&s.path, &ide.docs[d].path))
    }

    /// A script that was made for a connection but is not connected yet (it was opened before the
    /// connection list was filled, or the connection came later) connects now, so that the popup
    /// knows the schema from the first key.  Tried again at most every ten seconds.
    fn ensure_connected(&mut self, ide: &mut Ide, app: &mut App, editor: ComponentId) {
        let Some(d) = ide.docs.iter().position(|d| d.editor.id() == editor) else {
            return;
        };
        let path = ide.docs[d].path.clone();
        let i = self.session_index(&path);
        if self.sessions[i].schema.is_some() || self.sessions[i].conn.is_some() {
            return;
        }
        if self
            .aids
            .schema_at
            .get(&i)
            .is_some_and(|t| t.elapsed().as_secs() < 10)
        {
            return;
        }
        self.aids.schema_at.insert(i, Instant::now());
        let name = match self.connection_of(ide, &path) {
            Some(n) => Some(n),
            None => {
                // A script with no connection has no tables to offer: take the connection the other
                // scripts use, or the only one there is (and remember it for this script).
                self.fill_combo(ide, app);
                let used = self
                    .sessions
                    .iter()
                    .rev()
                    .find(|s| s.def.is_some())
                    .and_then(|s| s.def.clone());
                let pick = used.or_else(|| (self.names.len() == 1).then(|| self.names[0].clone()));
                if let Some(n) = &pick {
                    ide.set_feature_setting(
                        app,
                        &format!("{SET_CONN}{}", key_of(&path)),
                        n.clone(),
                    );
                } else if self.names.is_empty() {
                    ide.set_status(
                        app,
                        "Completion needs a connection: Database Explorer > New Connection...",
                    );
                } else {
                    ide.set_status(app, "Choose the script's connection (the list in the SQL page): table and column names come from it.");
                }
                pick
            }
        };
        if let Some(name) = name {
            if let Err(e) = self.connect_session(ide, app, i, &name) {
                ide.set_status(app, format!("Completion: could not connect to {name}: {e}"));
            } else {
                self.fill_combo(ide, app);
            }
        }
    }

    fn complete(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        h: Handle<ccl::extra::CodeEdit>,
        pos: TextPos,
    ) {
        let editor = h.id();
        self.ensure_connected(ide, app, editor);
        let text = app[h].text();
        let offset = split::offset_of(&text, pos.line, pos.col);
        let (schema, engine) = match self
            .catalog_session(ide, app, editor)
            .map(|i| &self.sessions[i])
        {
            Some(s) => (s.schema.clone().unwrap_or_default(), s.engine),
            None => (Schema::default(), DbEngine::Sqlite),
        };
        let cat = Catalog::new(&schema, dialect_of(engine));
        let c = complete::complete(&text, offset, &cat);
        if c.items.is_empty() {
            return;
        }
        self.aids.shown = c.items.iter().map(|i| i.label.clone()).collect();
        let (l, col) = split::pos_of(&text, c.replace.start);
        let anchor = TextPos::new(l, col);
        let entries: Vec<CompletionEntry> = c
            .items
            .iter()
            .enumerate()
            .map(|(n, it)| CompletionEntry {
                label: it.label.clone(),
                kind: entry_kind(it.kind),
                detail: (!it.detail.is_empty()).then(|| it.detail.clone()),
                documentation: (!it.doc.is_empty()).then(|| it.doc.clone()),
                insert_text: it.insert_text.clone(),
                sort_text: Some(self.aids.ranked(&it.label, &it.sort_key)),
                tag: n,
                ..Default::default()
            })
            .collect();
        app[h].show_completions(anchor, entries);
    }

    /// Parameter help for the call around `pos`.
    fn signature(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        h: Handle<ccl::extra::CodeEdit>,
        pos: TextPos,
    ) {
        let text = app[h].text();
        let offset = split::offset_of(&text, pos.line, pos.col);
        let engine = self
            .catalog_session(ide, app, h.id())
            .map_or(DbEngine::Sqlite, |i| self.sessions[i].engine);
        let schema = Schema::default();
        let cat = Catalog::new(&schema, dialect_of(engine));
        match complete::signature_help(&text, offset, &cat) {
            Some(sig) => {
                let (label, range) = signature_label(&sig.signature, &sig.params, sig.active);
                let doc = (!sig.doc.is_empty()).then_some(sig.doc.as_str());
                app[h].show_signature(&label, doc, range, (0, 1));
            }
            None => app[h].hide_signature(),
        }
    }

    /// Hover text for the name at `pos`: a column's type and keys, a table's columns, a function's signature.
    fn hover(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        h: Handle<ccl::extra::CodeEdit>,
        pos: TextPos,
    ) {
        self.ensure_connected(ide, app, h.id());
        let text = app[h].text();
        let offset = split::offset_of(&text, pos.line, pos.col);
        let (schema, engine) = match self
            .catalog_session(ide, app, h.id())
            .map(|i| &self.sessions[i])
        {
            Some(s) => (s.schema.clone().unwrap_or_default(), s.engine),
            None => (Schema::default(), DbEngine::Sqlite),
        };
        let cat = Catalog::new(&schema, dialect_of(engine));
        if let Some(md) = hover_markdown(&text, offset, &cat, &schema) {
            app[h].show_hover(pos, &md);
        }
    }

    /// Reads the schema of the script in front again when a statement changed it, and now and then
    /// (the idle tick calls this; typing never waits for it).
    pub(super) fn refresh_schema(&mut self, app: &mut App) {
        let Some(cur) = self.current else { return };
        let Some(spec) = self.sessions[cur].spec.clone() else {
            return;
        };
        if self.sessions[cur].conn.is_none() {
            return;
        }
        let due = self.aids.dirty
            || self
                .aids
                .schema_at
                .get(&cur)
                .is_none_or(|t| t.elapsed().as_secs() >= 60);
        if !due {
            return;
        }
        self.aids.dirty = false;
        self.aids.schema_at.insert(cur, Instant::now());
        if let Ok(schema) = spec.schema(app) {
            let s = &mut self.sessions[cur];
            if s.schema.as_ref() != Some(&schema) {
                s.schema = Some(schema);
                s.checked = 0;
            }
        }
    }

    // ---- error marks ----------------------------------------------------------------------

    /// Checks the script in front when its text changed since the last look.
    pub(super) fn refresh_marks(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(cur) = self.current else { return };
        let Some(d) = ide.doc_index(&self.sessions[cur].path) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let text = app[editor].text();
        let hash = fnv(&text)
            ^ self.sessions[cur]
                .schema
                .as_ref()
                .map_or(0, |s| s.tables.len() as u64);
        if hash == self.sessions[cur].checked {
            return;
        }
        self.sessions[cur].checked = hash;
        let Some(schema) = self.sessions[cur].schema.as_ref() else {
            app[editor].set_diagnostics(Vec::new());
            return;
        };
        let cat = Catalog::new(schema, dialect_of(self.sessions[cur].engine));
        let diags: Vec<EditorDiagnostic> = inspect::inspect(&text, &cat)
            .into_iter()
            .map(|d| {
                let (a, b) = (
                    split::pos_of(&text, d.span.start),
                    split::pos_of(&text, d.span.end),
                );
                EditorDiagnostic {
                    range: TextRange::new(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)),
                    severity: match d.severity {
                        inspect::Severity::Error => DiagnosticSeverity::Error,
                        inspect::Severity::Warning => DiagnosticSeverity::Warning,
                        inspect::Severity::Info => DiagnosticSeverity::Info,
                    },
                    message: d.message,
                    source: Some("sql".into()),
                    code: Some(d.code.to_string()),
                    related: Vec::new(),
                }
            })
            .collect();
        app[editor].set_diagnostics(diags);
    }

    /// Ctrl+. in a script: the fixes of the problem at the caret (or the star expanded).
    pub(super) fn quick_fix(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(cur) = self.ensure_session(ide, app) else {
            return;
        };
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let caret = app[editor].caret();
        let offset = split::offset_of(&text, caret.line, caret.col);
        let Some(schema) = self.sessions[cur].schema.as_ref() else {
            ide.set_status(
                app,
                "Connect the script first: fixes need the database's tables.",
            );
            return;
        };
        let cat = Catalog::new(schema, dialect_of(self.sessions[cur].engine));
        let mut fixes: Vec<inspect::QuickFix> = inspect::inspect(&text, &cat)
            .into_iter()
            .filter(|d| d.span.start <= offset && offset <= d.span.end)
            .flat_map(|d| d.fixes)
            .collect();
        if let Some(f) = inspect::expand_wildcard(&text, offset, &cat) {
            fixes.push(f);
        }
        let pick = match fixes.len() {
            0 => {
                ide.set_status(app, "There is nothing to fix here.");
                return;
            }
            1 => 0,
            _ => {
                let titles: Vec<String> = fixes.iter().map(|f| f.title.clone()).collect();
                match super::super::super::code::quick_pick_dialog(
                    app,
                    "Quick fix",
                    "Choose a fix",
                    titles,
                    false,
                ) {
                    Some(i) => i,
                    None => return,
                }
            }
        };
        let edits: Vec<(TextRange, String)> = fixes[pick]
            .edits
            .iter()
            .map(|e| {
                let (a, b) = (
                    split::pos_of(&text, e.span.start),
                    split::pos_of(&text, e.span.end),
                );
                (
                    TextRange::new(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)),
                    e.new_text.clone(),
                )
            })
            .collect();
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.apply_edits(app, &edits));
        ide.set_status(app, fixes[pick].title.clone());
    }

    // ---- format -----------------------------------------------------------------------------

    /// Replaces the whole text of the script in front by `new` (one undo step).
    fn replace_all_text(&mut self, ide: &mut Ide, app: &mut App, d: usize, old: &str, new: String) {
        if new == old {
            return;
        }
        let editor = ide.docs[d].editor;
        let end = split::pos_of(old, old.len());
        let edits = [(
            TextRange::new(TextPos::new(0, 0), TextPos::new(end.0, end.1)),
            new,
        )];
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.apply_edits(app, &edits));
    }

    pub(super) fn format(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, text)) = self.script_text(ide, app) else {
            ide.set_status(app, "Open a SQL script first.");
            return;
        };
        let engine = self
            .current
            .map_or(DbEngine::Sqlite, |i| self.sessions[i].engine);
        let formatted = format::format(&text, dialect_of(engine), &FormatOptions::default());
        self.replace_all_text(ide, app, d, &text, formatted);
        ide.set_status(app, "The script is formatted.");
    }

    pub(super) fn uppercase_keywords(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, text)) = self.script_text(ide, app) else {
            ide.set_status(app, "Open a SQL script first.");
            return;
        };
        let engine = self
            .current
            .map_or(DbEngine::Sqlite, |i| self.sessions[i].engine);
        let new = uppercase_keywords_of(&text, dialect_of(engine));
        self.replace_all_text(ide, app, d, &text, new);
    }

    // ---- history ------------------------------------------------------------------------------

    pub(super) fn fill_history(&mut self, app: &mut App) {
        let (Some(list), Some(h)) = (self.history_list, self.history.as_ref()) else {
            return;
        };
        let text = self
            .history_filter
            .map(|f| app[f].text().to_string())
            .unwrap_or_default();
        let q = history::Query {
            text,
            ok: self.failed_only.then_some(false),
            ..Default::default()
        };
        let shown: Vec<history::Entry> = h.search(&q).into_iter().take(300).cloned().collect();
        let lines: Vec<String> = shown
            .iter()
            .map(|e| {
                let secs = e.time % 86400;
                format!(
                    "{:02}:{:02}  {:5}  {:>5} ms  {:12}  {}",
                    secs / 3600,
                    secs % 3600 / 60,
                    if e.ok { "ok" } else { "ERROR" },
                    e.millis,
                    one_line(&e.connection, 12),
                    one_line(&e.sql, 140)
                )
            })
            .collect();
        app[list].items_mut().set_from_vec(lines);
        self.history_shown = shown;
    }

    /// 0: insert the entry in the script; 1: run it again; 2: toggle "failed only"; 3: clear.
    pub(super) fn history_action(&mut self, ide: &mut Ide, app: &mut App, action: u8) {
        match action {
            2 => {
                self.failed_only = !self.failed_only;
                self.fill_history(app);
            }
            3 => {
                if app.message_dlg(
                    "SQL",
                    "Clear the whole query history?",
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                ) == ModalResult::Yes
                {
                    if let Some(h) = self.history.as_mut() {
                        h.clear();
                    }
                    self.fill_history(app);
                }
            }
            _ => {
                let Some(list) = self.history_list else {
                    return;
                };
                let Some(e) = usize::try_from(app[list].item_index())
                    .ok()
                    .and_then(|i| self.history_shown.get(i))
                    .cloned()
                else {
                    ide.set_status(app, "Select an entry of the history first.");
                    return;
                };
                if action == 0 {
                    self.insert_text(
                        ide,
                        app,
                        &format!(
                            "{}\n",
                            e.sql.trim_end_matches(';').trim_end().to_string() + ";"
                        ),
                    );
                } else {
                    let Some(cur) = self.ensure_session(ide, app) else {
                        return;
                    };
                    if self.sessions[cur].conn.is_none()
                        && !self.pick_default_connection(ide, app, cur)
                    {
                        return;
                    }
                    let dialect = dialect_of(self.sessions[cur].engine);
                    let Some(items) = self.items_of(
                        app,
                        cur,
                        0,
                        vec![Statement {
                            start: 0,
                            end: e.sql.len(),
                            text: e.sql.clone(),
                            line: 0,
                        }],
                        dialect,
                    ) else {
                        return;
                    };
                    self.start_job(ide, app, cur, items, false);
                }
            }
        }
    }

    /// Inserts `text` at the caret of the script in front (a new script when none is).
    fn insert_text(&mut self, ide: &mut Ide, app: &mut App, text: &str) {
        let doc = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path));
        let d = match doc {
            Some(d) => d,
            None => {
                let Some(path) = self.new_script(ide, app, None) else {
                    return;
                };
                let Some(d) = ide.doc_index(&path) else {
                    return;
                };
                d
            }
        };
        let editor = ide.docs[d].editor;
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.insert_text(app, text));
    }

    // ---- snippets -----------------------------------------------------------------------------

    pub(super) fn save_snippet(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, text)) = self.script_text(ide, app) else {
            ide.set_status(app, "Open a SQL script first.");
            return;
        };
        let editor = ide.docs[d].editor;
        let sql = if app[editor].has_selection() {
            app[editor].selected_text()
        } else {
            let caret = app[editor].caret();
            let statements = split::split_for(&text, self.script_dialect(ide, &ide.docs[d].path));
            match split::statement_at(&statements, split::offset_of(&text, caret.line, caret.col)) {
                Some(k) => statements[k].text.clone(),
                None => {
                    ide.set_status(app, "There is no statement to keep here.");
                    return;
                }
            }
        };
        let Some(name) = super::super::super::code::input_dialog(
            app,
            "Save Snippet",
            "Name of the snippet:",
            &one_line(&sql, 30),
        ) else {
            return;
        };
        let connection = self
            .current
            .and_then(|i| self.sessions[i].def.clone())
            .unwrap_or_default();
        if let Some(h) = self.history.as_mut() {
            h.save_snippet(&name, &sql, &connection);
        }
        ide.set_status(app, format!("Snippet {name} saved."));
    }

    pub(super) fn insert_snippet(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(h) = self.history.as_ref() else {
            return;
        };
        let snippets: Vec<_> = h.snippets().to_vec();
        if snippets.is_empty() {
            ide.set_status(
                app,
                "No snippet is saved yet (SQL: Save the Statement as a Snippet).",
            );
            return;
        }
        let names: Vec<String> = snippets
            .iter()
            .map(|s| format!("{}   {}", s.name, one_line(&s.sql, 60)))
            .collect();
        let Some(i) = super::super::super::code::quick_pick_dialog(
            app,
            "Insert a snippet",
            "Type a snippet name",
            names,
            false,
        ) else {
            return;
        };
        let text = format!(
            "{}\n",
            snippets[i].sql.trim_end_matches(';').trim_end().to_string() + ";"
        );
        self.insert_text(ide, app, &text);
    }

    /// The snippets saved so far (for tests and the assistant).
    pub fn snippet_names(&self) -> Vec<String> {
        self.history
            .as_ref()
            .map(|h| h.snippets().iter().map(|s| s.name.clone()).collect())
            .unwrap_or_default()
    }

    // ---- the assistant --------------------------------------------------------------------------

    pub(super) fn ask_ai(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(cur) = self.ensure_session(ide, app) else {
            return;
        };
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let sql = if app[editor].has_selection() {
            app[editor].selected_text()
        } else {
            let caret = app[editor].caret();
            let statements = split::split_for(&text, self.script_dialect(ide, &ide.docs[d].path));
            match split::statement_at(&statements, split::offset_of(&text, caret.line, caret.col)) {
                Some(k) => statements[k].text.clone(),
                None => text.clone(),
            }
        };
        let s = &self.sessions[cur];
        let mut context = format!(
            "The user is in the SQL editor of Final Forge, on {} ({}).\n",
            s.def.clone().unwrap_or_else(|| "no connection".into()),
            s.engine.caption()
        );
        if let Some(schema) = &s.schema {
            context.push_str("The database's tables (columns, keys marked):\n");
            for t in schema.tables.iter().take(60) {
                let cols: Vec<String> = t
                    .columns
                    .iter()
                    .take(40)
                    .map(|c| {
                        format!(
                            "{}{} {}",
                            c.name,
                            if t.primary_key.contains(&c.name) {
                                "*"
                            } else {
                                ""
                            },
                            c.data_type
                        )
                    })
                    .collect();
                context.push_str(&format!("- {}({})\n", t.qualified_name(), cols.join(", ")));
            }
        }
        if let Some(last_error) = s.messages.iter().rev().find(|m| m.contains("ERROR")) {
            context.push_str(&format!("The last error:\n{last_error}\n"));
        }
        context.push_str(&format!("The statement:\n{sql}\n"));
        let shown = format!(
            "Explain or improve this SQL statement:\n{}",
            one_line(&sql, 200)
        );
        ide.assistant_ask(app, &shown, &context);
    }
}

// ---- go to definition, usages, rename -----------------------------------------------------------

impl SqlEditorFeature {
    /// The catalog of the script in front (an empty one without a connection: aliases and WITH names still work).
    fn with_catalog<R>(
        &self,
        ide: &Ide,
        app: &App,
        f: impl FnOnce(&Catalog<'_>, &str, usize) -> R,
    ) -> Option<R> {
        let d = ide.active_doc(app).filter(|i| is_sql(&ide.docs[*i].path))?;
        let editor = ide.docs[d].editor;
        let text = app[editor].text();
        let caret = app[editor].caret();
        let offset = split::offset_of(&text, caret.line, caret.col);
        let session = self
            .sessions
            .iter()
            .find(|s| crate::designer::workspace::same_path(&s.path, &ide.docs[d].path));
        let (schema, engine) = match session {
            Some(s) => (s.schema.clone().unwrap_or_default(), s.engine),
            None => (Schema::default(), DbEngine::Sqlite),
        };
        let cat = Catalog::new(&schema, dialect_of(engine));
        Some(f(&cat, &text, offset))
    }

    fn go_to_definition(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        editor: Handle<ccl::extra::CodeEdit>,
        pos: TextPos,
    ) {
        let text = app[editor].text();
        let offset = split::offset_of(&text, pos.line, pos.col);
        let found = self
            .catalog_session(ide, app, editor.id())
            .map(|i| &self.sessions[i]);
        let (schema, engine) = match found {
            Some(s) => (s.schema.clone().unwrap_or_default(), s.engine),
            None => (Schema::default(), DbEngine::Sqlite),
        };
        let cat = Catalog::new(&schema, dialect_of(engine));
        let Some(u) = usages::find_usages(&text, &cat, offset) else {
            ide.set_status(app, "There is no definition here.");
            return;
        };
        match u.definition {
            Some(Definition::InText(span)) => {
                let (l, c) = split::pos_of(&text, span.start);
                app[editor].goto(TextPos::new(l, c));
            }
            Some(Definition::Table(t)) => {
                let cols = schema
                    .table(&t)
                    .map(|ti| {
                        ti.columns
                            .iter()
                            .map(|c| c.name.clone())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                ide.set_status(app, format!("{t} is a table of the database ({cols})."));
            }
            Some(Definition::Column { table, name }) => {
                let ty = schema
                    .table(&table)
                    .and_then(|ti| ti.column(&name))
                    .map(|c| c.data_type.clone())
                    .unwrap_or_default();
                ide.set_status(
                    app,
                    format!("{table}.{name} is a column of the database ({ty})."),
                );
            }
            None => ide.set_status(app, "There is no definition here."),
        }
    }

    /// Shift+F12: every use of the name at the caret is selected.
    pub(super) fn find_usages(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, _)) = self.script_text(ide, app) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let found = self
            .with_catalog(ide, app, |cat, text, offset| {
                usages::find_usages(text, cat, offset).map(|u| {
                    (
                        u.name,
                        u.occurrences
                            .iter()
                            .map(|s| (split::pos_of(text, s.start), split::pos_of(text, s.end)))
                            .collect::<Vec<_>>(),
                    )
                })
            })
            .flatten();
        match found {
            Some((name, spans)) if !spans.is_empty() => {
                let sels: Vec<(TextPos, TextPos)> = spans
                    .iter()
                    .map(|(a, b)| (TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)))
                    .collect();
                app[editor].set_selections(&sels);
                ide.set_status(
                    app,
                    format!(
                        "{} use{} of {name} (all selected).",
                        spans.len(),
                        if spans.len() == 1 { "" } else { "s" }
                    ),
                );
            }
            _ => ide.set_status(app, "There is no table, column or alias here."),
        }
    }

    /// F2: renames the alias, WITH name, table or column at the caret in the script.
    pub(super) fn rename_symbol(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((d, text)) = self.script_text(ide, app) else {
            return;
        };
        let editor = ide.docs[d].editor;
        let current = self
            .with_catalog(ide, app, |cat, text, offset| {
                usages::prepare_rename(text, cat, offset).map(|(_, name)| name)
            })
            .flatten();
        let Some(current) = current else {
            ide.set_status(app, "There is nothing to rename here.");
            return;
        };
        let Some(new) = super::super::super::code::input_dialog(
            app,
            "Rename",
            &format!("Rename {current} (in this script) to:"),
            &current,
        ) else {
            return;
        };
        let edits = self
            .with_catalog(ide, app, |cat, text, offset| {
                usages::rename(text, cat, offset, &new)
            })
            .unwrap_or_else(|| Err("no script".into()));
        match edits {
            Ok(edits) => {
                let edits: Vec<(TextRange, String)> = edits
                    .iter()
                    .map(|e| {
                        let (a, b) = (
                            split::pos_of(&text, e.span.start),
                            split::pos_of(&text, e.span.end),
                        );
                        (
                            TextRange::new(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)),
                            e.new_text.clone(),
                        )
                    })
                    .collect();
                let n = edits.len();
                app.with_taken_as::<ccl::extra::CodeEdit, _>(editor.id(), |app, e| {
                    e.apply_edits(app, &edits)
                });
                ide.set_status(
                    app,
                    format!("Renamed {n} place{}.", if n == 1 { "" } else { "s" }),
                );
            }
            Err(e) => ide.set_status(app, e),
        }
    }

    /// Renames the symbol at byte `offset` of the script in front without asking (for tests and the assistant).
    pub fn rename_at(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        new_name: &str,
    ) -> Result<usize, String> {
        let Some((d, text)) = self.script_text(ide, app) else {
            return Err("no script".into());
        };
        let editor = ide.docs[d].editor;
        let edits = self
            .with_catalog(ide, app, |cat, text, offset| {
                usages::rename(text, cat, offset, new_name)
            })
            .unwrap_or_else(|| Err("no script".into()))?;
        let edits: Vec<(TextRange, String)> = edits
            .iter()
            .map(|e| {
                let (a, b) = (
                    split::pos_of(&text, e.span.start),
                    split::pos_of(&text, e.span.end),
                );
                (
                    TextRange::new(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)),
                    e.new_text.clone(),
                )
            })
            .collect();
        let n = edits.len();
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor.id(), |app, e| {
            e.apply_edits(app, &edits)
        });
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_names_rank_first_within_their_match_class() {
        let mut a = AidState::default();
        a.chose("orders");
        a.chose("customers");
        assert!(a.ranked("customers", "0acustomers") < a.ranked("orders", "0aorders"));
        assert!(a.ranked("orders", "0aorders") < a.ranked("products", "0aproducts"));
        assert!(
            a.ranked("zzz", "0a") < a.ranked("a", "1a"),
            "the match class decides first"
        );
    }

    #[test]
    fn a_ddl_statement_makes_the_schema_stale() {
        let mut a = AidState::default();
        a.note_statement("select 1");
        assert!(!a.dirty);
        a.note_statement("  alter table t add c int");
        assert!(a.dirty);
    }

    #[test]
    fn the_active_parameter_is_marked_in_the_signature() {
        let params = vec!["s".to_string(), "start".to_string(), "length".to_string()];
        let (label, r) = signature_label("SUBSTR(s, start [, length])", &params, 1);
        assert_eq!(r.map(|(a, b)| &label[a..b]), Some("start"));
    }
}
