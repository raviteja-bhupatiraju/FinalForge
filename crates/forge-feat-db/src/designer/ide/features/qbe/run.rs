//! Running the query and the files of a builder.

use super::*;

impl QbeFeature {
    // ---- running -----------------------------------------------------------------------

    pub(super) fn destroy_run(app: &mut App, made: &[ComponentId]) {
        for id in made.iter().rev() {
            if app.exists(*id) {
                app.destroy(*id);
            }
        }
    }

    /// Runs the query on a connection of its own and shows the first rows below.
    pub fn run(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        // The whole query runs (the pane's text when the canvas shows all of it: the user's last word).
        let sql = if self.depth(i) == 0 {
            self.current_sql(app, i)
        } else {
            self.root_query(i).to_sql()
        };
        if sql.trim().is_empty() {
            ide.set_status(app, "The query is empty: add a table first.");
            return;
        }
        // Parameters (`:name`) come from the parameters panel (the ones with no value are asked for) and
        // are bound: the engine gets them apart from the SQL.
        self.run_text(ide, app, i, &sql, false);
    }

    /// Runs `sql` with `bound` parameter values on a connection of its own and shows the first rows.
    /// (One place runs the query: a worker thread with Cancel replaces it here.)
    pub fn run_sql(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        sql: &str,
        bound: &[(String, String)],
    ) {
        let limit: usize = app[self.builders[i].rows_edit]
            .text()
            .trim()
            .parse()
            .unwrap_or(200)
            .clamp(1, 100_000);
        if bound.is_empty() {
            self.run_async(ide, app, i, sql, limit);
        } else {
            self.run_bound(ide, app, i, sql, bound, limit);
        }
    }

    /// Forgets the last run's rows and what showed them.
    pub(super) fn clear_results(&mut self, app: &mut App, i: usize) {
        let old = std::mem::take(&mut self.builders[i].run_made);
        Self::destroy_run(app, &old);
        let results = self.builders[i].results;
        let old_children: Vec<ComponentId> = app
            .control(results)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let keep = self.builders[i].x.params_panel.id();
        for c in old_children.into_iter().filter(|c| *c != keep) {
            app.destroy(c);
        }
        self.builders[i].last = None;
        self.builders[i].result_grid = None;
    }

    pub(super) fn open_session(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
    ) -> Result<(), String> {
        let conn_name = self.builders[i].connection.clone();
        let def = Self::definition(ide, app, &conn_name)
            .ok_or_else(|| format!("{conn_name} is not a connection definition any more."))?;
        let spec = def.spec().ok_or_else(|| {
            format!("{conn_name} is not complete: Database Explorer > Edit Connection.")
        })?;
        let conn = crate::sqlrun::run::connect(app, &spec, false)?;
        match SqlSession::new(app, conn, spec.engine, false) {
            Ok(s) => {
                self.builders[i].session = Some(s);
                self.builders[i].session_conn = Some(conn);
                Ok(())
            }
            Err(e) => {
                crate::sqlrun::run::disconnect(app, conn);
                Err(e)
            }
        }
    }

    /// Starts the query on a thread of its own: the window stays alive and Cancel stops it.
    pub(super) fn run_async(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        sql: &str,
        limit: usize,
    ) {
        if self.builders[i]
            .session
            .as_ref()
            .is_some_and(SqlSession::is_running)
        {
            self.say(app, i, "A query is running: Cancel it first.");
            return;
        }
        self.clear_results(app, i);
        if self.builders[i].session.is_none()
            && let Err(e) = self.open_session(ide, app, i)
        {
            self.say(app, i, &e);
            ide.set_status(app, e);
            return;
        }
        let started = self.builders[i]
            .session
            .as_mut()
            .map(|s| s.start(sql, limit, 0));
        match started {
            Some(Ok(())) => self.say(app, i, "Running... (Cancel stops it)"),
            Some(Err(e)) => {
                self.say(app, i, &format!("The query failed: {e}"));
                ide.set_status(app, format!("The query failed: {e}"));
            }
            None => {}
        }
    }

    /// Whether a query is running on builder `i`.
    pub fn is_running(&self, i: usize) -> bool {
        self.builders[i]
            .session
            .as_ref()
            .is_some_and(SqlSession::is_running)
    }

    /// The outcome of the running query, when it has finished (`true`).
    pub fn poll_run(&mut self, ide: &mut Ide, app: &mut App, i: usize) -> bool {
        let Some(r) = self.builders[i].session.as_mut().and_then(SqlSession::poll) else {
            return false;
        };
        match r {
            Ok(Outcome::Rows(rs)) if std::mem::take(&mut self.builders[i].x.explain) => {
                self.show_plan(ide, app, i, rs)
            }
            Ok(Outcome::Rows(rs)) => {
                let text = format!(
                    "{} row(s) in {} ms{}.",
                    rs.rows.len(),
                    rs.millis,
                    if rs.more {
                        " (more are there: raise Rows)"
                    } else {
                        ""
                    }
                );
                self.show_rows(ide, app, i, rs);
                self.say(app, i, &text);
            }
            Ok(Outcome::Done { affected, millis }) => self.say(
                app,
                i,
                &format!("Done in {millis} ms ({affected} row(s) changed)."),
            ),
            Err(e) if e == cancelled_text() => {
                self.builders[i].x.explain = false;
                self.say(app, i, "The query was canceled.")
            }
            Err(e) => {
                self.builders[i].x.explain = false;
                self.say(app, i, &format!("The query failed: {e}"));
                ide.set_status(app, format!("The query failed: {e}"));
            }
        }
        true
    }

    /// Waits (at most about ten seconds) for the running query: for tests and scripts.
    pub fn wait_run(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        for _ in 0..1000 {
            if !self.is_running(i) || self.poll_run(ide, app, i) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn cancel_run(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let was = self.builders[i]
            .session
            .as_mut()
            .is_some_and(SqlSession::cancel);
        if was {
            self.say(app, i, "Canceling...");
        } else {
            ide.set_status(app, "No query is running.");
        }
    }

    /// The rows in a grid under the canvas.
    pub(super) fn show_rows(&mut self, ide: &mut Ide, app: &mut App, i: usize, rs: ResultSet) {
        let me = ide.component_id();
        let results = self.builders[i].results;
        let g = app.create_control::<StringGrid>(Some(me), results);
        {
            let grid = &mut app[g];
            grid.ctl.set_align(Align::Client);
            grid.set_fixed_cols(0);
            grid.set_fixed_rows(1);
            let mut o = grid.options();
            o.include(GridOption::ColSizing);
            o.include(GridOption::RowSelect);
            grid.set_options(o);
            grid.columns_mut().clear();
            grid.update_columns();
            for c in &rs.columns {
                let w = (c.name.chars().count() as i32 * 9 + 24).clamp(70, 260);
                grid.add_column(&c.name, w);
            }
            grid.update_columns();
            grid.set_row_count(rs.rows.len() + 1);
            for (c, col) in rs.columns.iter().enumerate() {
                grid.set_cell(c, 0, col.name.clone());
            }
            for (r, row) in rs.rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    grid.set_cell(c, r + 1, cell.shown().to_string());
                }
            }
        }
        self.builders[i].result_grid = Some(g.id());
        self.builders[i].last = Some(rs);
    }

    /// Runs with parameters bound by the engine, on the UI thread (the thread of a run takes no
    /// parameters yet, so this one cannot be canceled).
    pub(super) fn run_bound(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        sql: &str,
        bound: &[(String, String)],
        limit: usize,
    ) {
        let conn_name = self.builders[i].connection.clone();
        let Some(def) = Self::definition(ide, app, &conn_name) else {
            ide.set_status(
                app,
                format!("{conn_name} is not a connection definition any more."),
            );
            return;
        };
        let Some(spec) = def.spec() else {
            ide.set_status(
                app,
                format!("{conn_name} is not complete: Database Explorer > Edit Connection."),
            );
            return;
        };
        self.clear_results(app, i);
        let kinds = self.param_kinds(i);
        let results = self.builders[i].results;
        let me = ide.component_id();
        let conn = match spec.make(app) {
            Ok(c) => c,
            Err(e) => {
                self.say(app, i, &e);
                return;
            }
        };
        let Some(q) = app
            .classes
            .construct(&spec.engine.query_class())
            .map(|c| app.insert_boxed(c, Some(me)))
        else {
            app.destroy(conn);
            return;
        };
        let lines = if self.builders[i].query.dialect == Dialect::Generic {
            sql.lines().map(String::from).collect()
        } else {
            dm::preview_sql(&sql.lines().map(String::from).collect::<Vec<_>>(), limit)
        };
        if let Some(c) = app.get_dyn_mut(q) {
            let _ = c.set_prop("Connection", Value::Ref(Some(conn)));
            let _ = c.set_prop("SQL", Value::List(lines));
            if !bound.is_empty() {
                let _ = c.set_prop("Params", param_items_typed(bound, &kinds));
            }
        }
        let started = Instant::now();
        match app.open_data_set(q) {
            Ok(()) => {
                let src = app.create::<ccl::db::DataSource>(Some(me));
                app[src].set_data_set(Some(q));
                let g = app.create_control::<ccl::db::DBGrid>(Some(me), results);
                if let Some(c) = app.control_mut(g.id()) {
                    c.ctl_mut().set_align(Align::Client);
                }
                app[g].set_data_source(Some(src.id()));
                self.builders[i].run_made = vec![conn, q, src.id()];
                let rows = ccl::db::data_set(app, q).map_or(0, |d| d.record_count());
                self.say(
                    app,
                    i,
                    &format!(
                        "{rows} row(s) in {} ms (at most {limit} shown).",
                        started.elapsed().as_millis()
                    ),
                );
            }
            Err(e) => {
                self.builders[i].run_made = vec![conn, q];
                self.say(app, i, &format!("The query failed: {e}"));
                ide.set_status(app, format!("The query failed: {e}"));
            }
        }
    }

    // ---- files -------------------------------------------------------------------------

    pub(super) fn confirm_close(&mut self, app: &mut App, i: usize) -> bool {
        let _ = (app, i);
        true
    }

    /// Saves the query: where it was saved before, else a file chosen.
    pub fn save(&mut self, ide: &mut Ide, app: &mut App, i: usize, as_new: bool) {
        let mut path = self.builders[i].file.clone().filter(|_| !as_new);
        if path.is_none() {
            let dir = ide
                .project_root
                .clone()
                .map(|r| r.join(".forge").join("queries"))
                .unwrap_or_default();
            let mut name = dir
                .join(format!("query{}.{EXT}", self.builders[i].number))
                .to_string_lossy()
                .into_owned();
            if !ccl::dialogs::prompt_for_file_name(
                app,
                &mut name,
                &format!("Visual queries (*.{EXT})|*.{EXT}|All files|*.*"),
                EXT,
                "Save the Visual Query",
                &dir.to_string_lossy(),
                true,
            ) {
                return;
            }
            path = Some(PathBuf::from(name));
        }
        let Some(path) = path else { return };
        self.remember_positions(app, i);
        let file = QueryFile {
            connection: self.builders[i].connection.clone(),
            query: self.root_query(i),
            params: self.builders[i].x.params.clone(),
        };
        match file.to_toml().and_then(|t| {
            if let Some(d) = path.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            std::fs::write(&path, t).map_err(|e| e.to_string())
        }) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                app[self.builders[i].page].set_caption(&name);
                self.builders[i].file = Some(path.clone());
                ide.set_status(app, format!("Saved {}.", path.display()));
            }
            Err(e) => app.show_message(&format!("The query could not be saved: {e}")),
        }
    }

    pub(super) fn open_file(&mut self, ide: &mut Ide, app: &mut App) {
        let dir = ide
            .project_root
            .clone()
            .map(|r| r.join(".forge").join("queries"))
            .unwrap_or_default();
        let mut name = String::new();
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            &format!("Visual queries (*.{EXT})|*.{EXT}|All files|*.*"),
            EXT,
            "Open a Visual Query",
            &dir.to_string_lossy(),
            false,
        ) {
            return;
        }
        let _ = self.open_path(ide, app, std::path::Path::new(&name));
    }

    /// Opens the saved query at `path` in a tab of its own.
    pub fn open_path(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &std::path::Path,
    ) -> Option<usize> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                app.show_message(&format!("{} could not be read: {e}", path.display()));
                return None;
            }
        };
        let f = match QueryFile::from_toml(&text, Dialect::Generic) {
            Ok(f) => f,
            Err(e) => {
                app.show_message(&format!("{} is not a visual query: {e}", path.display()));
                return None;
            }
        };
        let conn = f.connection.clone();
        let i = self.open_builder(ide, app, &conn, None, Some(f))?;
        self.builders[i].file = Some(path.to_path_buf());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        app[self.builders[i].page].set_caption(&name);
        Some(i)
    }
}
