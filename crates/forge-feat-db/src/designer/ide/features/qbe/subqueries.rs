//! Queries inside the query: set operations, derived tables, WITH, subqueries, EXISTS.

use super::*;

impl QbeFeature {
    // ---- queries inside the query ------------------------------------------------------------

    /// An empty query for a part of builder `i`'s (same dialect and server).
    pub(super) fn child_query(&self, i: usize) -> Query {
        let q = &self.builders[i].query;
        let mut c = Query::new(q.dialect);
        c.sql_server = q.sql_server;
        c
    }

    /// The whole query: the one on the canvas put back into the ones around it.
    pub fn root_query(&self, i: usize) -> Query {
        let b = &self.builders[i];
        let mut cur = b.query.clone();
        for f in b.frames.iter().rev() {
            let mut parent = f.parent.clone();
            f.step.set(&mut parent, cur);
            cur = parent;
        }
        cur
    }

    /// How many queries enclose the one on the canvas.
    pub fn depth(&self, i: usize) -> usize {
        self.builders[i].frames.len()
    }

    /// `Query > UNION 1 > derived table t`: where the canvas is.
    pub fn path_text(&self, i: usize) -> String {
        let b = &self.builders[i];
        let mut parts = vec!["Query".to_string()];
        for f in &b.frames {
            parts.push(f.step.label(&f.parent));
        }
        parts.join(" > ")
    }

    /// Opens the part `step` of the query on the canvas for editing (the canvas shows it until Back).
    pub(super) fn enter(&mut self, ide: &mut Ide, app: &mut App, i: usize, step: Step) -> bool {
        self.remember_positions(app, i);
        let b = &mut self.builders[i];
        let Some(child) = step.get(&b.query).cloned() else {
            return false;
        };
        let parent = std::mem::replace(&mut b.query, child);
        let (undo, redo) = (std::mem::take(&mut b.undo), std::mem::take(&mut b.redo));
        b.frames.push(Frame {
            parent,
            step,
            undo,
            redo,
        });
        b.fitted = 0;
        self.refresh(ide, app, i, true);
        self.announce_path(ide, app, i);
        true
    }

    /// Back from a part to the query around it (the part's edits stay: one undo step of the outer one).
    pub fn up(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        self.remember_positions(app, i);
        let b = &mut self.builders[i];
        let Some(f) = b.frames.pop() else {
            ide.set_status(app, "This is the whole query: there is nothing around it.");
            return;
        };
        let child = std::mem::replace(&mut b.query, f.parent);
        b.undo = f.undo;
        b.redo = f.redo;
        self.push_undo_silently(i);
        f.step.set(&mut self.builders[i].query, child);
        self.builders[i].fitted = 0;
        self.refresh(ide, app, i, true);
        self.announce_path(ide, app, i);
    }

    pub(super) fn announce_path(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let text = if self.depth(i) == 0 {
            "Editing the whole query.".to_string()
        } else {
            format!(
                "Editing {}: Back (or Query Builder: Back) returns to the query around it.",
                self.path_text(i)
            )
        };
        ide.set_status(app, text.clone());
        self.say(app, i, &text);
    }

    /// The parts of the query on the canvas that can be opened: label and place.
    pub(super) fn parts(&self, i: usize) -> Vec<(String, Step)> {
        let q = &self.builders[i].query;
        let mut out = Vec::new();
        for (k, u) in q.unions.iter().enumerate() {
            out.push((format!("{} {}", u.op.sql(), k + 1), Step::Union(k)));
        }
        for (k, c) in q.ctes.iter().enumerate() {
            out.push((format!("WITH {}", c.name), Step::Cte(k)));
        }
        for t in &q.tables {
            if matches!(t.source, Source::Query(_)) {
                out.push((
                    format!("derived table {}", q.alias_of(t.id)),
                    Step::Derived(t.id),
                ));
            }
        }
        for (k, f) in q.fields.iter().enumerate() {
            if let Some(s) = &f.sub {
                out.push((
                    format!("{} {} (subquery)", f.column, s.op.sql()),
                    Step::Sub(k),
                ));
            }
        }
        for (k, e) in q.exists.iter().enumerate() {
            out.push((
                format!("{}EXISTS {}", if e.negated { "NOT " } else { "" }, k + 1),
                Step::Exists(k),
            ));
        }
        out
    }

    pub fn add_set_op(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let ops = [
            SetOp::Union,
            SetOp::UnionAll,
            SetOp::Intersect,
            SetOp::Except,
        ];
        let items: Vec<String> = ops
            .iter()
            .map(|o| {
                format!(
                    "{}: {}",
                    o.sql(),
                    match o {
                        SetOp::Union => "the rows of both, without duplicates",
                        SetOp::UnionAll => "the rows of both, duplicates kept",
                        SetOp::Intersect => "only the rows in both",
                        SetOp::Except => "the rows of this query that the next lacks",
                    }
                )
            })
            .collect();
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Add a Set Operation",
            "The query combined with this one has the same columns",
            items,
            false,
        ) else {
            return;
        };
        self.add_set_op_kind(ide, app, i, ops[k]);
    }

    /// Adds an empty part combined with `op` and opens it.
    pub fn add_set_op_kind(&mut self, ide: &mut Ide, app: &mut App, i: usize, op: SetOp) {
        self.push_undo(i);
        let child = self.child_query(i);
        let q = &mut self.builders[i].query;
        q.unions.push(Union {
            op,
            query: Box::new(child),
        });
        let at = q.unions.len() - 1;
        self.refresh(ide, app, i, true);
        self.enter(ide, app, i, Step::Union(at));
    }

    pub fn add_derived_table(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let mut alias = format!("t{}", self.builders[i].query.tables.len() + 1);
        if !ccl::dialogs::input_query(
            app,
            "Derived Table",
            "Alias of the derived table:",
            &mut alias,
        ) || alias.trim().is_empty()
        {
            return;
        }
        self.add_derived_named(ide, app, i, alias.trim());
    }

    /// Adds an empty derived table `alias` and opens it.
    pub fn add_derived_named(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        alias: &str,
    ) -> u32 {
        self.push_undo(i);
        let child = self.child_query(i);
        let n = self.builders[i].query.tables.len() as i32;
        let id = self.builders[i]
            .query
            .add_derived(child, alias, 20 + n * 230, 20);
        self.refresh(ide, app, i, true);
        self.enter(ide, app, i, Step::Derived(id));
        id
    }

    pub fn add_with_query(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let mut name = format!("cte{}", self.builders[i].query.ctes.len() + 1);
        if !ccl::dialogs::input_query(app, "WITH Query", "Name of the WITH query:", &mut name)
            || name.trim().is_empty()
        {
            return;
        }
        self.add_with_named(ide, app, i, name.trim());
    }

    /// Adds an empty WITH query `name` and opens it; `false` when the name is taken.
    pub fn add_with_named(&mut self, ide: &mut Ide, app: &mut App, i: usize, name: &str) -> bool {
        if self.builders[i]
            .query
            .ctes
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name))
            || self.builders[i].schema.table(name).is_some()
        {
            ide.set_status(
                app,
                format!("{name} is a table or a WITH query already: pick another name."),
            );
            return false;
        }
        self.push_undo(i);
        let child = self.child_query(i);
        let q = &mut self.builders[i].query;
        q.ctes.push(CteDef {
            name: name.to_string(),
            columns: Vec::new(),
            query: Box::new(child),
        });
        let at = q.ctes.len() - 1;
        self.refresh(ide, app, i, true);
        self.enter(ide, app, i, Step::Cte(at))
    }

    /// A subquery as the condition of the selected field of the grid (`IN`, `NOT IN`, `=`, `<`, `>`),
    /// or an `EXISTS` condition of the query; opens the subquery to be built.
    pub fn subquery_condition(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let row = app[self.builders[i].grid].row();
        let field = (row >= 1 && row <= self.builders[i].query.fields.len()).then(|| row - 1);
        let mut items: Vec<(String, Option<SubOp>, Option<bool>)> = Vec::new();
        if let Some(fi) = field {
            let col = self.builders[i].query.fields[fi].column.clone();
            for op in [SubOp::In, SubOp::NotIn, SubOp::Eq, SubOp::Lt, SubOp::Gt] {
                items.push((format!("{col} {} (subquery)", op.sql()), Some(op), None));
            }
        }
        items.push(("EXISTS (subquery)".into(), None, Some(false)));
        items.push(("NOT EXISTS (subquery)".into(), None, Some(true)));
        let labels: Vec<String> = items.iter().map(|x| x.0.clone()).collect();
        let hint = if field.is_none() {
            "Select a row of the field grid to compare it with a subquery"
        } else {
            "The subquery returns one column (or one value for = < >)"
        };
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Subquery Condition",
            hint,
            labels,
            false,
        ) else {
            return;
        };
        match (items[k].1, items[k].2, field) {
            (Some(op), _, Some(fi)) => self.add_subquery_for(ide, app, i, fi, op),
            (_, Some(negated), _) => self.add_exists(ide, app, i, negated),
            _ => {}
        }
    }

    /// Makes an empty subquery the condition of field `fi` (`column op (subquery)`) and opens it.
    pub fn add_subquery_for(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        fi: usize,
        op: SubOp,
    ) {
        if fi >= self.builders[i].query.fields.len() {
            return;
        }
        self.push_undo(i);
        let child = self.child_query(i);
        self.builders[i].query.fields[fi].sub = Some(SubCriterion {
            op,
            query: Box::new(child),
        });
        self.refresh(ide, app, i, true);
        self.enter(ide, app, i, Step::Sub(fi));
    }

    /// Adds an `[NOT] EXISTS (subquery)` condition and opens the subquery.
    pub fn add_exists(&mut self, ide: &mut Ide, app: &mut App, i: usize, negated: bool) {
        self.push_undo(i);
        let child = self.child_query(i);
        let q = &mut self.builders[i].query;
        q.exists.push(ExistsCriterion {
            negated,
            query: Box::new(child),
        });
        let at = q.exists.len() - 1;
        self.refresh(ide, app, i, true);
        self.enter(ide, app, i, Step::Exists(at));
    }

    /// Lists the parts of the query (set operations, WITH queries, derived tables, subqueries, EXISTS)
    /// to open one, or to remove one.
    pub fn edit_part(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let parts = self.parts(i);
        if parts.is_empty() {
            ide.set_status(app, "The query has no parts yet: add a set operation, a derived table, a WITH query or a subquery condition (Query Builder: More).");
            return;
        }
        let mut items = Vec::new();
        for (label, _) in &parts {
            items.push(format!("Edit {label}"));
        }
        for (label, _) in &parts {
            items.push(format!("Remove {label}"));
        }
        let Some(k) = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Parts of the Query",
            "Edit opens it on the canvas; Back returns",
            items,
            false,
        ) else {
            return;
        };
        let n = parts.len();
        let step = parts[k % n].1;
        if k < n {
            self.enter(ide, app, i, step);
        } else {
            self.push_undo(i);
            let q = &mut self.builders[i].query;
            match step {
                Step::Union(x) => {
                    q.unions.remove(x);
                }
                Step::Cte(x) => {
                    let name = q.ctes.remove(x).name;
                    // The boxes reading it go with it.
                    let gone: Vec<u32> = q.tables.iter().filter(|t| matches!(&t.source, Source::Table(n) if n.eq_ignore_ascii_case(&name))).map(|t| t.id).collect();
                    for id in gone {
                        q.remove_table(id);
                    }
                }
                Step::Derived(id) => q.remove_table(id),
                Step::Sub(x) => {
                    if let Some(f) = q.fields.get_mut(x) {
                        f.sub = None;
                    }
                }
                Step::Exists(x) => {
                    q.exists.remove(x);
                }
            }
            self.refresh(ide, app, i, true);
        }
    }

    /// Opens the `k`-th part of the query ([`Self::parts`] order) on the canvas.
    pub fn enter_part(&mut self, ide: &mut Ide, app: &mut App, i: usize, k: usize) -> bool {
        match self.parts(i).get(k).map(|p| p.1) {
            Some(step) => self.enter(ide, app, i, step),
            None => false,
        }
    }

    /// The menu of the More button: everything the toolbar has no room for.
    pub fn more_menu(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let me = ide.component_id();
        let view = self.builders[i].view;
        let popup = self.fresh_popup(app, me, i);
        let rels = self.builders[i].rels_only;
        let nested = self.depth(i) > 0;
        let entries: [(&str, &str, bool, bool); 17] = [
            (
                "Add a &Set Operation (UNION, INTERSECT, EXCEPT)...",
                ADD_SET_OP,
                false,
                true,
            ),
            (
                "Add a &Derived Table (a query as a table)...",
                ADD_DERIVED,
                false,
                true,
            ),
            ("Add a &WITH Query...", ADD_WITH, false, true),
            (
                "S&ubquery Condition on the Selected Field...",
                SUBQUERY,
                false,
                true,
            ),
            ("&Edit or Remove a Part...", EDIT_PART, false, true),
            ("Back to the &Enclosing Query", UP, false, nested),
            ("-", "", false, true),
            (
                "&Arrange the Tables Automatically",
                AUTO_LAYOUT,
                false,
                true,
            ),
            (
                "Show Only the &Joined and Shown Columns",
                RELATIONS_ONLY,
                rels,
                true,
            ),
            ("Zoom &In", ZOOM_IN, false, true),
            ("Zoom &Out", ZOOM_OUT, false, true),
            ("Zoom to &100%", ZOOM_RESET, false, true),
            ("-", "", false, true),
            ("&Copy the Selected Tables", COPY_TABLES, false, true),
            (
                "&Paste Tables",
                PASTE_TABLES,
                false,
                !self.copied.is_empty(),
            ),
            (
                "Use the Selected &Result Cell as a Criterion",
                CRITERION_FROM_RESULT,
                false,
                true,
            ),
            (
                "Save the Diagram as an &Image...",
                EXPORT_IMAGE,
                false,
                true,
            ),
        ];
        let mut acts: Vec<(ComponentId, &'static str)> = Vec::new();
        for (caption, cmd, checked, enabled) in entries {
            let item = app.create_menu_item(Some(me), popup, caption);
            if !cmd.is_empty() {
                app[item].set_checked(checked);
                app[item].set_enabled(enabled);
                acts.push((item.id(), cmd));
            }
        }
        let pos = app.client_to_form(view.id(), Point::new(10, 0));
        let Some(chosen) = app.popup(popup, me, pos, Some(view.id())) else {
            return;
        };
        let Some(cmd) = acts.iter().find(|(c, _)| *c == chosen).map(|(_, c)| *c) else {
            return;
        };
        self.execute(ide, app, cmd);
    }
}
