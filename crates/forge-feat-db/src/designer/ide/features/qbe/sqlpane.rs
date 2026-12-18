//! The SQL pane and the SQL editor behind a builder.

use super::*;

impl QbeFeature {
    // ---- the SQL pane ------------------------------------------------------------------

    /// The SQL pane was typed in: read it into the model when the designer can draw it.
    pub fn read_sql_pane(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        self.builders[i].edited = None;
        let text = app[self.builders[i].sql].text();
        // What was typed in the pane is the user's word: the script gets it as written.
        if let Some(o) = &mut self.builders[i].origin {
            o.locked = None;
        }
        if self.depth(i) == 0 {
            self.push_to_editor(ide, app, i, &text);
        }
        let (dialect, schema) = (
            self.builders[i].query.dialect,
            self.builders[i].schema.clone(),
        );
        match parse_sql(&text, Some(&schema), dialect) {
            Ok(mut q) => {
                // Keep the boxes where the user had them.
                for t in &mut q.tables {
                    if let Some(old) = self.builders[i]
                        .query
                        .tables
                        .iter()
                        .find(|o| o.source == t.source && o.alias == t.alias)
                    {
                        t.x = old.x;
                        t.y = old.y;
                    }
                }
                self.push_undo(i);
                self.builders[i].query = q;
                self.builders[i].beyond = None;
                self.refresh(ide, app, i, false);
                self.say(app, i, "The SQL is drawn above.");
            }
            Err(e) => {
                self.builders[i].beyond = Some(e.clone());
                self.say(app, i, &format!("The SQL is beyond the designer: {e}. It runs as typed; the designer is not updated."));
                self.sync_params(app, i);
            }
        }
    }

    // ---- the SQL editor behind a builder -------------------------------------------------

    /// Opens (or brings forward) the visual query of `text[start..end]`, a statement of the script
    /// `path`.  The SQL is read tolerantly; the query and the script then follow each other.
    #[allow(clippy::too_many_arguments)]
    pub fn open_from_sql(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        conn: &str,
        path: &Path,
        text: &str,
        start: usize,
        end: usize,
    ) -> Option<usize> {
        let existing = self.builders.iter().position(|b| {
            b.origin.as_ref().is_some_and(|o| {
                crate::designer::workspace::same_path(&o.path, path) && o.start == start
            })
        });
        let i = match existing {
            Some(i) => i,
            None => self.open_builder(ide, app, conn, None, None)?,
        };
        let sql = text.get(start..end)?.to_string();
        self.builders[i].origin = Some(Origin {
            path: path.to_path_buf(),
            start,
            end,
            snapshot: text.to_string(),
            statement: sql.clone(),
            locked: None,
            dataset: None,
        });
        if existing.is_some()
            && let Some(pc) = ide.editor_pages
        {
            let page = self.builders[i].page.id();
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
        }
        self.load_from_editor(ide, app, i, &sql);
        Some(i)
    }

    /// The SQL editor of a query dataset asked for the Query Editor: its tab, linked to the
    /// dataset's `SQL` property (the property and the drawing follow each other).
    pub fn open_pending_dataset(&mut self, ide: &mut Ide, app: &mut App) -> Option<usize> {
        if let Some(r) = crate::designer::data_editors::take_script_request() {
            self.open_script(ide, app, r);
            return None;
        }
        let req = crate::designer::data_editors::take_visual_request()?;
        let link = Some((req.surface, req.target));
        let existing = self
            .builders
            .iter()
            .position(|b| b.origin.as_ref().is_some_and(|o| o.dataset == link));
        let pc = ide.editor_pages?;
        let i = match existing {
            Some(i) => i,
            None => {
                let dialect = req.spec.as_ref().map_or(Dialect::Generic, |s| {
                    Dialect::from_engine(s.engine.engine())
                });
                let defs = ide
                    .with_feature::<DbExplorerFeature, _>(app, |f, _, _| {
                        f.definitions()
                            .into_iter()
                            .map(|(d, _)| d)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let conn = req
                    .spec
                    .as_ref()
                    .and_then(|s| {
                        defs.iter().find(|d| {
                            d.engine.eq_ignore_ascii_case(s.engine.engine())
                                && d.database.trim().eq_ignore_ascii_case(s.database.trim())
                        })
                    })
                    .map_or_else(|| "(dataset connection)".to_string(), |d| d.name.clone());
                self.counter += 1;
                let number = self.counter;
                let me = ide.component_id();
                let b = Self::build(
                    app,
                    me,
                    pc,
                    number,
                    &conn,
                    Query::new(dialect),
                    req.schema.clone(),
                    None,
                );
                self.builders.push(b);
                let i = self.builders.len() - 1;
                self.wire(ide, app, i);
                self.refresh(ide, app, i, true);
                ide.editor_page_changed(app);
                i
            }
        };
        let page = self.builders[i].page.id();
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
        app[self.builders[i].page].set_caption(format!("Query: {}", req.name));
        self.builders[i].origin = Some(Origin {
            path: PathBuf::new(),
            start: 0,
            end: req.sql.len(),
            snapshot: req.sql.clone(),
            statement: req.sql.clone(),
            locked: None,
            dataset: link,
        });
        if req.sql.trim().is_empty() {
            self.say(app, i, "Linked to the dataset: draw the query; its SQL is written to the dataset's SQL property.");
        } else {
            self.load_from_editor(ide, app, i, &req.sql);
        }
        ide.set_status(app, "Visual query linked to the dataset's SQL: edits here and in the SQL editor follow each other.");
        Some(i)
    }

    /// A script of several statements: the SQL script editor, on the connection of the component;
    /// what is typed there goes back to the component's `Script`.
    pub(super) fn open_script(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        r: crate::designer::data_editors::ScriptRequest,
    ) {
        let defs = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, _| {
                f.definitions()
                    .into_iter()
                    .map(|(d, _)| d)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let conn = r
            .spec
            .as_ref()
            .and_then(|s| {
                defs.iter().find(|d| {
                    d.engine.eq_ignore_ascii_case(s.engine.engine())
                        && d.database.trim().eq_ignore_ascii_case(s.database.trim())
                })
            })
            .map(|d| d.name.clone());
        if let Some(k) = self.script_links.iter().position(|l| l.target == r.target) {
            // Already open: bring it forward.
            let path = self.script_links[k].path.clone();
            if ide.doc_index(&path).is_some() {
                ide.open_file(app, &path, None);
                return;
            }
            self.script_links.remove(k);
        }
        let made = ide
            .with_feature::<super::sqleditor::SqlEditorFeature, _>(app, |f, ide, app| {
                f.new_script(ide, app, conn.as_deref())
            })
            .flatten();
        let Some(path) = made else {
            ide.set_status(app, "The SQL script editor did not open.");
            return;
        };
        if let Some(d) = ide.doc_index(&path) {
            let editor = ide.docs[d].editor;
            app[editor].set_text(&r.text);
        }
        self.script_links.push(ScriptLink {
            path,
            surface: r.surface,
            target: r.target,
            snapshot: r.text,
        });
        ide.set_status(app, format!("{}.Script is open in the SQL script editor (several statements): what you type goes back to the component.", r.name));
    }

    /// The scripts linked to components: new text is written to the component's `Script`.
    pub(super) fn sync_script_links(&mut self, ide: &mut Ide, app: &mut App) {
        let mut k = 0;
        while k < self.script_links.len() {
            let (path, surface, target) = (
                self.script_links[k].path.clone(),
                self.script_links[k].surface,
                self.script_links[k].target,
            );
            let Some(d) = ide.doc_index(&path).filter(|_| app.exists(target)) else {
                self.script_links.remove(k);
                continue;
            };
            let text = app[ide.docs[d].editor].text();
            if text != self.script_links[k].snapshot {
                self.script_links[k].snapshot = text.clone();
                let done = app
                    .with_taken_as::<crate::designer::DesignSurface, _>(surface, |app, s| {
                        s.set_property(app, target, "Script", &text)
                    });
                if matches!(done, Some(Ok(()))) {
                    ide.refresh(app);
                }
            }
            k += 1;
        }
    }

    pub(super) fn keep_positions(&self, i: usize, q: &mut Query) {
        for t in &mut q.tables {
            if let Some(old) = self.builders[i]
                .query
                .tables
                .iter()
                .find(|o| o.source == t.source && o.alias == t.alias)
            {
                t.x = old.x;
                t.y = old.y;
            }
        }
    }

    /// The linked statement changed in the script: read it into the designer, tolerantly.  SQL that
    /// is broken keeps the last good drawing; SQL that is only partly drawable is drawn as far as
    /// it goes and stays as written (the designer does not write to it until it is exact again).
    pub(super) fn load_from_editor(&mut self, ide: &mut Ide, app: &mut App, i: usize, sql: &str) {
        let (dialect, schema) = (
            self.builders[i].query.dialect,
            self.builders[i].schema.clone(),
        );
        let t = parse_sql_tolerant(sql, Some(&schema), dialect);
        self.builders[i].syncing = true;
        match (t.query, t.problem) {
            (Some(mut q), None) => {
                self.keep_positions(i, &mut q);
                self.push_undo(i);
                self.builders[i].query = q;
                if let Some(o) = &mut self.builders[i].origin {
                    o.locked = None;
                }
                self.refresh(ide, app, i, true);
                self.say(
                    app,
                    i,
                    "Linked to the SQL editor: the query and the script follow each other.",
                );
            }
            (query, Some(p)) => {
                let drawn = query.is_some();
                if let Some(mut q) = query {
                    self.keep_positions(i, &mut q);
                    self.push_undo(i);
                    self.builders[i].query = q;
                }
                if let Some(o) = &mut self.builders[i].origin {
                    o.locked = Some(p.message.clone());
                }
                self.refresh(ide, app, i, false);
                let sqle = self.builders[i].sql;
                self.builders[i].filling = true;
                app[sqle].set_text(sql);
                let b = &mut self.builders[i];
                b.filling = false;
                b.edited = None;
                b.beyond = Some(p.message.clone());
                let at = p
                    .offset
                    .map(|o| crate::sqlrun::split::pos_of(sql, o))
                    .map_or(String::new(), |(l, c)| {
                        format!(" (line {}, column {})", l + 1, c + 1)
                    });
                let note = if drawn {
                    format!(
                        "Partly drawn: {}{at}. The SQL in the editor is kept as written; visual changes are not written to it until it is fixed.",
                        p.message
                    )
                } else {
                    format!(
                        "SQL has errors \u{2014} visual view is showing last valid state: {}{at}",
                        p.message
                    )
                };
                self.say(app, i, &note);
            }
            (None, None) => {}
        }
        self.builders[i].syncing = false;
    }

    /// The designer's SQL replaces the linked statement of the script (only the part that differs, as
    /// one undo step of the editor); the rest of the script stays as it is.
    pub(super) fn push_to_editor(&mut self, ide: &mut Ide, app: &mut App, i: usize, new_sql: &str) {
        if self.builders[i].syncing {
            return;
        }
        let Some(o) = self.builders[i].origin.clone() else {
            return;
        };
        if o.locked.is_some() {
            return;
        }
        if let Some((surface, target)) = o.dataset {
            // A dataset's SQL property: set as a design change (an undo step of the designer).
            if !app.exists(target) {
                self.builders[i].origin = None;
                return;
            }
            if o.snapshot != new_sql {
                let prop = crate::designer::data_editors::sql_prop(app, target);
                let done = app
                    .with_taken_as::<crate::designer::DesignSurface, _>(surface, |app, s| {
                        s.set_property(app, target, prop, new_sql)
                    });
                if let Some(oo) = &mut self.builders[i].origin {
                    oo.snapshot = new_sql.to_string();
                    oo.statement = new_sql.to_string();
                    oo.end = new_sql.len();
                }
                if matches!(done, Some(Ok(()))) {
                    ide.refresh(app);
                }
            }
            return;
        }
        let Some(d) = ide.doc_index(&o.path) else {
            self.builders[i].origin = None;
            return;
        };
        let editor = ide.docs[d].editor;
        let text = app[editor].text();
        let (s, e) = track_range(&o.snapshot, &text, o.start, o.end);
        let old = text.get(s..e).unwrap_or("").to_string();
        let (a, b, mid) = minimal_replacement(&old, new_sql);
        if !(a == b && mid.is_empty()) {
            let (ls, cs) = crate::sqlrun::split::pos_of(&text, s + a);
            let (le, ce) = crate::sqlrun::split::pos_of(&text, s + b);
            let edit = (
                TextRange::new(TextPos::new(ls, cs), TextPos::new(le, ce)),
                mid.to_string(),
            );
            app.with_taken_as::<CodeEdit, _>(editor.id(), |app, ed| ed.apply_edits(app, &[edit]));
        }
        let full = format!("{}{}{}", &text[..s], new_sql, &text[e..]);
        if let Some(o) = &mut self.builders[i].origin {
            o.start = s;
            o.end = s + new_sql.len();
            o.snapshot = full;
            o.statement = new_sql.to_string();
        }
    }

    /// The linked scripts, a moment after they changed: the statement of each linked query is read again.
    pub(super) fn sync_from_editors(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .last_sync
            .is_some_and(|t| t.elapsed().as_millis() < 300)
            || self.builders.iter().all(|b| b.origin.is_none())
        {
            return;
        }
        self.last_sync = Some(Instant::now());
        for i in 0..self.builders.len() {
            let Some(o) = self.builders[i].origin.clone() else {
                continue;
            };
            if let Some((_, target)) = o.dataset {
                if !app.exists(target) {
                    self.builders[i].origin = None;
                    self.say(
                        app,
                        i,
                        "The dataset is gone: the query is no longer linked to it.",
                    );
                    continue;
                }
                let cur = crate::designer::data_editors::sql_text(app, target);
                if cur != o.snapshot {
                    if let Some(oo) = &mut self.builders[i].origin {
                        oo.snapshot = cur.clone();
                        oo.statement = cur.clone();
                        oo.end = cur.len();
                    }
                    self.load_from_editor(ide, app, i, &cur);
                }
                continue;
            }
            let Some(d) = ide.doc_index(&o.path) else {
                self.builders[i].origin = None;
                self.say(
                    app,
                    i,
                    "The SQL script was closed: the query is no longer linked to it.",
                );
                continue;
            };
            let text = app[ide.docs[d].editor].text();
            if text == o.snapshot {
                continue;
            }
            let (s, e) = track_range(&o.snapshot, &text, o.start, o.end);
            let stmt = text.get(s..e).unwrap_or("").to_string();
            if let Some(o) = &mut self.builders[i].origin {
                o.start = s;
                o.end = e;
                o.snapshot = text.clone();
            }
            if stmt != o.statement {
                if let Some(o) = &mut self.builders[i].origin {
                    o.statement = stmt.clone();
                }
                self.load_from_editor(ide, app, i, &stmt);
            }
        }
    }

    /// The SQL to run: the pane's text (the user's last word).
    pub fn current_sql(&self, app: &App, i: usize) -> String {
        app[self.builders[i].sql].text()
    }

    /// The SQL goes into a new script of the SQL editor, on the query's connection.
    pub(super) fn open_in_sql_editor(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let sql = if self.depth(i) == 0 {
            self.current_sql(app, i)
        } else {
            self.root_query(i).to_sql()
        };
        let conn = self.builders[i].connection.clone();
        let made = ide
            .with_feature::<super::sqleditor::SqlEditorFeature, _>(app, |f, ide, app| {
                f.new_script(ide, app, Some(&conn))
            })
            .flatten();
        match made.and_then(|p| ide.doc_index(&p)) {
            Some(d) => {
                let editor = ide.docs[d].editor;
                app[editor].set_text(&sql);
                ide.set_status(
                    app,
                    "The query's SQL is in a new SQL script: Run (Ctrl+Enter) runs it there.",
                );
            }
            None => {
                app.set_clipboard_text(&sql);
                ide.set_status(
                    app,
                    "The SQL editor did not open: the SQL is on the clipboard.",
                );
            }
        }
    }
}
