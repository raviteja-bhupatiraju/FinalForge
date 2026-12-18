//! The context menus of the canvas and the grid.

use super::*;

impl QbeFeature {
    // ---- menus -------------------------------------------------------------------------

    pub(super) fn context_menu(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        hit: &DiagramHitArgs,
    ) {
        if let Some(k) = hit.edge_key.clone() {
            self.join_menu(ide, app, i, &k, Some(hit.pos));
            return;
        }
        let me = ide.component_id();
        let view = self.builders[i].view;
        let popup = self.fresh_popup(app, me, i);
        #[derive(Clone)]
        enum Act {
            Remove(u32),
            Alias(u32),
            AllColumns(u32),
            NoColumns(u32),
            EditSub(u32),
            Add,
            Fit,
            Command(&'static str),
        }
        let mut acts: Vec<(ComponentId, Act)> = Vec::new();
        let mut add = |app: &mut App, caption: &str, a: Option<Act>| {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(a) = a {
                acts.push((item.id(), a));
            }
        };
        let derived = |id: u32| {
            matches!(
                self.builders[i].query.table(id).map(|t| &t.source),
                Some(Source::Query(_))
            )
        };
        let nested = !self.builders[i].frames.is_empty();
        match hit.key.as_deref().and_then(|k| k.parse::<u32>().ok()) {
            Some(id) => {
                if derived(id) {
                    add(app, "&Edit the Subquery", Some(Act::EditSub(id)));
                    add(app, "-", None);
                }
                add(app, "Show &All Columns", Some(Act::AllColumns(id)));
                add(app, "&Hide All Columns", Some(Act::NoColumns(id)));
                add(app, "Set &Alias...", Some(Act::Alias(id)));
                add(app, "&Copy Tables", Some(Act::Command(COPY_TABLES)));
                add(app, "-", None);
                add(app, "&Remove Table from the Query", Some(Act::Remove(id)));
            }
            None => {
                add(app, "&Add Table...", Some(Act::Add));
                add(
                    app,
                    "Add a &Derived Table...",
                    Some(Act::Command(ADD_DERIVED)),
                );
                add(
                    app,
                    "Add a &Set Operation (UNION...)...",
                    Some(Act::Command(ADD_SET_OP)),
                );
                add(app, "Add a &WITH Query...", Some(Act::Command(ADD_WITH)));
                add(
                    app,
                    "&Edit or Remove a Part...",
                    Some(Act::Command(EDIT_PART)),
                );
                if nested {
                    add(app, "&Back to the Enclosing Query", Some(Act::Command(UP)));
                }
                add(app, "-", None);
                add(app, "&Arrange the Tables", Some(Act::Command(AUTO_LAYOUT)));
                add(app, "&Fit to Window", Some(Act::Fit));
                add(app, "&Paste Tables", Some(Act::Command(PASTE_TABLES)));
            }
        }
        let pos = app.client_to_form(view.id(), hit.pos);
        let Some(chosen) = app.popup(popup, me, pos, Some(view.id())) else {
            return;
        };
        let Some(act) = acts
            .iter()
            .find(|(c, _)| *c == chosen)
            .map(|(_, a)| a.clone())
        else {
            return;
        };
        match act {
            Act::Remove(id) => {
                self.push_undo(i);
                self.builders[i].query.remove_table(id);
                self.refresh(ide, app, i, true);
            }
            Act::AllColumns(id) => {
                self.push_undo(i);
                let cols = self.table_columns(i, id);
                let q = &mut self.builders[i].query;
                for c in cols {
                    match q.fields.iter_mut().find(|f| {
                        f.table == Some(id) && f.column == c && f.aggregate == Aggregate::None
                    }) {
                        Some(f) => f.show = true,
                        None => q.fields.push(QField::column(id, &c)),
                    }
                }
                self.refresh(ide, app, i, true);
            }
            Act::NoColumns(id) => {
                self.push_undo(i);
                let q = &mut self.builders[i].query;
                q.fields.retain(|f| {
                    f.table != Some(id)
                        || !f.criteria.is_empty()
                        || f.sort != Sort::None
                        || f.aggregate != Aggregate::None
                });
                for f in q.fields.iter_mut().filter(|f| f.table == Some(id)) {
                    f.show = false;
                }
                self.refresh(ide, app, i, true);
            }
            Act::Alias(id) => {
                let mut alias = self.builders[i]
                    .query
                    .table(id)
                    .map(|t| t.alias.clone())
                    .unwrap_or_default();
                if ccl::dialogs::input_query(
                    app,
                    "Table Alias",
                    "Alias (empty: the table's name):",
                    &mut alias,
                ) {
                    self.push_undo(i);
                    if let Some(t) = self.builders[i].query.table_mut(id) {
                        t.alias = alias.trim().to_string();
                    }
                    self.refresh(ide, app, i, true);
                }
            }
            Act::Add => self.add_table_dialog(ide, app, i),
            Act::Fit => app[view].fit_within(0.75),
            Act::EditSub(id) => {
                self.enter(ide, app, i, Step::Derived(id));
            }
            Act::Command(cmd) => self.execute(ide, app, cmd),
        }
    }

    pub(super) fn table_columns(&self, i: usize, id: u32) -> Vec<String> {
        let b = &self.builders[i];
        match b.query.table(id).map(|t| &t.source) {
            Some(Source::Table(n)) => b.cte_columns(n).unwrap_or_else(|| {
                b.schema
                    .table(n)
                    .map(|t| t.columns.iter().map(|c| c.name.clone()).collect())
                    .unwrap_or_default()
            }),
            Some(Source::Query(q)) => output_names(q),
            None => Vec::new(),
        }
    }

    pub(super) fn fresh_popup(&mut self, app: &mut App, me: ComponentId, i: usize) -> ComponentId {
        let popup = match self.builders[i].popup.filter(|p| app.exists(*p)) {
            Some(p) => p,
            None => {
                let p = app.create::<PopupMenu>(Some(me)).id();
                self.builders[i].popup = Some(p);
                p
            }
        };
        for item in app.menu_items(popup) {
            app.destroy(item);
        }
        popup
    }

    /// Changes join `k` to `kind` (one undo step).
    pub fn set_join_kind(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        k: usize,
        kind: JoinKind,
    ) {
        if k >= self.builders[i].query.joins.len() || self.builders[i].query.joins[k].kind == kind {
            return;
        }
        self.push_undo(i);
        self.builders[i].query.joins[k].kind = kind;
        self.refresh(ide, app, i, true);
    }

    /// The menu of a join line: its kind, its comparison, remove.  `pos`: where the user clicked
    /// (the middle of the view when it was a double click).
    pub(super) fn join_menu(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        edge_key: &str,
        pos: Option<Point>,
    ) {
        let Some(k) = edge_key
            .strip_prefix('j')
            .and_then(|n| n.parse::<usize>().ok())
        else {
            return;
        };
        if k >= self.builders[i].query.joins.len() {
            return;
        }
        let me = ide.component_id();
        let view = self.builders[i].view;
        let popup = self.fresh_popup(app, me, i);
        let dialect = self.builders[i].query.dialect;
        let current = self.builders[i].query.joins[k].kind;
        let (left, right) = {
            let q = &self.builders[i].query;
            (q.alias_of(q.joins[k].left), q.alias_of(q.joins[k].right))
        };
        #[derive(Clone, Copy)]
        enum Act {
            Kind(JoinKind),
            Compare,
            Swap,
            Remove,
        }
        let mut acts: Vec<(ComponentId, Act)> = Vec::new();
        for kind in JoinKind::ALL {
            let mut caption = kind.label().to_string();
            if !supports_join(dialect, kind) {
                caption.push_str(&format!(" - not in {}", dialect.name()));
            }
            // The meaning of Left/Right is of the two boxes named.
            let caption = match kind {
                JoinKind::Left => format!("Left join: every row of {left}"),
                JoinKind::Right => format!("Right join: every row of {right}"),
                _ => caption,
            };
            let item = app.create_menu_item(Some(me), popup, &caption);
            app[item].set_checked(kind == current);
            app[item].set_enabled(supports_join(dialect, kind));
            acts.push((item.id(), Act::Kind(kind)));
        }
        let sep = app.create_menu_item(Some(me), popup, "-");
        let _ = sep;
        for (caption, a) in [
            (
                "Edit the &condition (columns of both tables, the foreign key first)...",
                Act::Compare,
            ),
            ("&Swap the two tables' sides", Act::Swap),
            ("&Remove the join", Act::Remove),
        ] {
            let item = app.create_menu_item(Some(me), popup, caption);
            acts.push((item.id(), a));
        }
        let at = pos
            .unwrap_or_else(|| Point::new(app[view].ctl.width() / 2, app[view].ctl.height() / 2));
        let pos = app.client_to_form(view.id(), at);
        let Some(chosen) = app.popup(popup, me, pos, Some(view.id())) else {
            return;
        };
        let Some(act) = acts.iter().find(|(c, _)| *c == chosen).map(|(_, a)| *a) else {
            return;
        };
        match act {
            Act::Kind(kind) if kind != current => self.set_join_kind(ide, app, i, k, kind),
            Act::Kind(_) => {}
            Act::Swap => {
                self.push_undo(i);
                let j = &mut self.builders[i].query.joins[k];
                std::mem::swap(&mut j.left, &mut j.right);
                for p in &mut j.pairs {
                    std::mem::swap(&mut p.0, &mut p.1);
                }
                j.kind = match j.kind {
                    JoinKind::Left => JoinKind::Right,
                    JoinKind::Right => JoinKind::Left,
                    o => o,
                };
                self.refresh(ide, app, i, true);
            }
            Act::Remove => {
                self.push_undo(i);
                self.builders[i].query.joins.remove(k);
                self.refresh(ide, app, i, true);
            }
            Act::Compare => self.edit_join_condition(ide, app, i, k),
        }
    }
}
