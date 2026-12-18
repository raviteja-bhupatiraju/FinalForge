//! Compare Schemas: a target database (the one that would change) against a source (another
//! connection of the Database Explorer, or a saved snapshot).  The differences are a list the
//! user ticks; the migration of the ticked ones is shown as a script, with the script that takes
//! it back; Apply goes through the same preview and rollback as the table designer.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::checklst::CheckListBox;
use ccl::component::ComponentId;
use ccl::db::schema::Schema;
use ccl::stdctrls::{ComboBox, Label, Memo};
use ccl::types::*;

use super::script::{self, Choice};
use super::ui;
use super::{DbDesignerFeature, Target};
use crate::designer::dbmodule::ErdFile;
use crate::designer::ide::features::with_feature;
use crate::sqltools::ddl::{self, RiskLevel};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::migrate;
use crate::sqltools::schemadiff::{self, DiffKind, Migration, SchemaDiff};

const SNAPSHOT_ITEM: &str = "(a snapshot or model file...)";

/// The source of a comparison.
#[derive(Clone)]
pub struct Source {
    pub name: String,
    pub schema: Schema,
    pub dialect: Dialect,
    /// The views, triggers and the rest of a live database; `None` for a snapshot file (it holds
    /// the tables only: the target's views and triggers are then left alone).
    pub objects: Option<crate::sqltools::objects::Objects>,
    /// The source's tables as definitions, when it is a model file (it keeps checks, comments and
    /// index options that a read schema does not).
    pub defs: Option<Vec<ddl::TableDef>>,
}

/// What the dialog holds between its controls' events.
#[derive(Default)]
pub struct State {
    pub target: Option<Target>,
    pub source: Option<Source>,
    pub diff: SchemaDiff,
    pub checked: Vec<bool>,
}

impl State {
    pub fn target_dialect(&self) -> Dialect {
        self.target
            .as_ref()
            .map_or(Dialect::Generic, |t| script::dialect_of(t.spec.engine))
    }

    /// The migration of the entries that are ticked.
    pub fn migration(&self) -> Migration {
        schemadiff::migration(self.target_dialect(), &self.diff, &self.checked)
    }

    /// The list's lines.
    pub fn lines(&self) -> Vec<String> {
        let d = self.target_dialect();
        self.diff
            .entries
            .iter()
            .map(|e| {
                let bang = ddl::risks(d, std::slice::from_ref(&e.change))
                    .iter()
                    .any(|r| r.level == RiskLevel::Danger);
                let tag = match e.kind {
                    DiffKind::Added => "+",
                    DiffKind::Removed => "-",
                    DiffKind::Changed => "~",
                };
                format!(
                    "{}{tag} {}: {}",
                    if bang { "! " } else { "" },
                    e.table,
                    e.text()
                )
            })
            .collect()
    }
}

/// The dialog.
#[derive(Clone)]
pub struct CompareDialog {
    pub form: ComponentId,
    pub state: Rc<RefCell<State>>,
    pub ide: ComponentId,
    pub target: ComponentId,
    pub source: ComponentId,
    pub list: ComponentId,
    pub up: ComponentId,
    pub down: ComponentId,
    pub summary: ComponentId,
}

impl CompareDialog {
    pub fn new(
        app: &mut App,
        ide: ComponentId,
        names: &[String],
        target: Option<&str>,
    ) -> CompareDialog {
        let f = ui::form(app, "Compare Schemas", 1000, 660);
        let top = ui::panel(app, f, f, Align::Top, 70);
        ui::label(app, f, top, "&Target (this one would change):", 12, 10, 220);
        let t_items: Vec<&str> = names.iter().map(String::as_str).collect();
        let tname = target
            .map(str::to_string)
            .or_else(|| names.first().cloned())
            .unwrap_or_default();
        let t = ui::combo(app, f, top, &t_items, &tname, 240, 6, 240, true);
        ui::label(app, f, top, "&Source (the model to match):", 12, 40, 220);
        let mut s_items: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|n| !n.eq_ignore_ascii_case(&tname))
            .collect();
        s_items.push(SNAPSHOT_ITEM);
        let first = s_items.first().copied().unwrap_or("");
        let s = ui::combo(app, f, top, &s_items, first, 240, 36, 240, true);
        let compare = ui::button(app, f, top, "&Compare", 500, 34, 100);
        ui::label(
            app,
            f,
            top,
            "+ added   - removed   ~ changed   ! loses data",
            620,
            40,
            360,
        );
        let bar = ui::panel(app, f, f, Align::Bottom, 44);
        let summary = ui::label(app, f, bar, "", 280, 13, 400);
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let tools = iconbar::icon_bar(
            app,
            f,
            bar,
            "CmpDlg",
            vec![
                tool(
                    "all",
                    "list-checks",
                    "Check All",
                    "",
                    "tick every difference",
                ),
                tool(
                    "none",
                    "list-x",
                    "Uncheck All",
                    "",
                    "untick every difference",
                ),
                SEP,
                tool(
                    "reverse",
                    "undo-2",
                    "Reverse Script",
                    "",
                    "show the script that takes the ticked changes back",
                ),
                tool(
                    "files",
                    "file-output",
                    "Migration Files",
                    "",
                    "write the ticked changes as a versioned up/down migration (timestamped, Flyway or Liquibase)",
                ),
                SEP,
                tool(
                    "apply",
                    "play",
                    "Apply to Target",
                    "",
                    "review the script, then run it on the target in one transaction (where the database allows)",
                ),
            ],
        );
        tools.place(app, Rect::bounds(4, 6, tools.width, 30));
        let btns = ui::dialog_buttons(app, f, bar, &[("Close", ModalResult::Cancel, 80)]);
        let list_panel = ui::panel(app, f, f, Align::Left, 440);
        let list = app.create_control::<CheckListBox>(Some(f), list_panel);
        app[list].ctl.set_align(Align::Client);
        let pages = app.create_control::<ccl::comctrls::PageControl>(Some(f), f);
        app[pages].ctl.set_align(Align::Client);
        let up_sheet = app.create_control::<ccl::comctrls::TabSheet>(Some(f), pages.id());
        app[up_sheet].set_caption("Migration script");
        let up = ui::memo(app, f, up_sheet.id(), Align::Client, "");
        let down_sheet = app.create_control::<ccl::comctrls::TabSheet>(Some(f), pages.id());
        app[down_sheet].set_caption("Reverse script");
        let down = ui::memo(app, f, down_sheet.id(), Align::Client, "");
        for m in [up, down] {
            if let Some(c) = app.control_mut(m) {
                c.ctl_mut().set_font(Font {
                    name: "Consolas".into(),
                    size: 10,
                    ..Font::default()
                });
            }
        }
        let d = CompareDialog {
            form: f,
            state: Rc::new(RefCell::new(State::default())),
            ide,
            target: t,
            source: s,
            list: list.id(),
            up,
            down,
            summary,
        };
        // Events.
        let dd = d.clone();
        ui::on_click(app, compare, move |app| dd.compare(app));
        let _ = btns;
        let dd = d.clone();
        tools.on(app, "all", move |app| dd.check_all(app, true));
        let dd = d.clone();
        tools.on(app, "none", move |app| dd.check_all(app, false));
        let dd = d.clone();
        tools.on(app, "reverse", move |app| dd.show_reverse(app));
        let dd = d.clone();
        tools.on(app, "files", move |app| dd.export_files(app));
        let dd = d.clone();
        tools.on(app, "apply", move |app| dd.apply(app));
        let dd = d.clone();
        app.get_mut::<CheckListBox>(d.list)
            .unwrap()
            .on_click_check
            .set(move |app, _, a| {
                let k = a.index;
                let on = app
                    .get::<CheckListBox>(dd.list)
                    .is_some_and(|l| l.checked(k));
                if let Some(c) = dd.state.borrow_mut().checked.get_mut(k) {
                    *c = on;
                }
                dd.redraw_scripts(app);
            });
        d
    }

    fn combo_text(&self, app: &App, id: ComponentId) -> String {
        app.get::<ComboBox>(id)
            .map(|c| c.text().to_string())
            .unwrap_or_default()
    }

    /// Reads both databases and lists the differences.
    pub fn compare(&self, app: &mut App) {
        let (tname, sname) = (
            self.combo_text(app, self.target),
            self.combo_text(app, self.source),
        );
        if tname.is_empty() {
            app.show_message("Choose the target: a connection of the Database Explorer.");
            return;
        }
        let ide = self.ide;
        let read = |app: &mut App, name: &str| -> Result<Target, String> {
            with_feature::<DbDesignerFeature, _>(app, ide, |f, ide, app| {
                f.reload(ide, app, name);
                f.target(ide, app, name)
            })
            .unwrap_or_else(|| Err("The IDE is busy.".into()))
        };
        let target = match read(app, &tname) {
            Ok(t) => t,
            Err(e) => {
                app.show_message(&format!("{tname}: {e}"));
                return;
            }
        };
        let source = if sname == SNAPSHOT_ITEM {
            match self.state.borrow().source.clone() {
                Some(s) if s.name.starts_with("snapshot:") => s,
                _ => {
                    let Some(s) = pick_snapshot(app) else { return };
                    s
                }
            }
        } else {
            match read(app, &sname) {
                Ok(t) => Source {
                    name: sname.clone(),
                    schema: t.schema,
                    dialect: script::dialect_of(t.spec.engine),
                    objects: Some(t.objects),
                    defs: None,
                },
                Err(e) => {
                    app.show_message(&format!("{sname}: {e}"));
                    return;
                }
            }
        };
        let td = script::dialect_of(target.spec.engine);
        let diff = match (&source.defs, &source.objects) {
            (Some(defs), Some(so)) => schemadiff::diff_defs(
                ddl::defs_of(&target.schema),
                td,
                &target.objects,
                defs.clone(),
                source.dialect,
                so,
            ),
            (_, Some(so)) => schemadiff::diff_with_objects(
                &target.schema,
                td,
                &target.objects,
                &source.schema,
                source.dialect,
                so,
            ),
            _ => schemadiff::diff(&target.schema, td, &source.schema, source.dialect),
        };
        {
            let mut st = self.state.borrow_mut();
            st.checked = vec![true; diff.entries.len()];
            st.diff = diff;
            st.target = Some(target);
            st.source = Some(source);
        }
        self.refresh(app);
    }

    /// The list, the scripts and the summary from the state.
    pub fn refresh(&self, app: &mut App) {
        let (lines, checked) = {
            let st = self.state.borrow();
            (st.lines(), st.checked.clone())
        };
        if let Some(l) = app.get_mut::<CheckListBox>(self.list) {
            l.clear();
            for (i, line) in lines.iter().enumerate() {
                let k = l.add(line.clone());
                l.set_checked(k, checked.get(i).copied().unwrap_or(false));
            }
        }
        self.redraw_scripts(app);
    }

    fn redraw_scripts(&self, app: &mut App) {
        let (up, down, summary) = {
            let st = self.state.borrow();
            let m = st.migration();
            let mut head = String::new();
            if !st.diff.views_missing.is_empty() {
                head.push_str(&format!("-- Views the source has and the target lacks (their definitions are not compared): {}\n", st.diff.views_missing.join(", ")));
            }
            if !st.diff.views_extra.is_empty() {
                head.push_str(&format!(
                    "-- Views only the target has: {}\n",
                    st.diff.views_extra.join(", ")
                ));
            }
            let body = |s: &ddl::Script| {
                if st.target.is_none() {
                    String::new()
                } else if s.statements.is_empty() {
                    "-- Nothing to do.".to_string()
                } else {
                    s.text()
                }
            };
            let risks = if st.target.is_none() {
                Vec::new()
            } else {
                migrate::warnings(st.target_dialect(), &m)
            };
            let tail = if risks.is_empty() {
                String::new()
            } else {
                format!(
                    "\n\n{}",
                    risks
                        .iter()
                        .map(|r| format!("-- {r}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            };
            let n = st.checked.iter().filter(|c| **c).count();
            let summary = if st.target.is_none() {
                "Choose the two databases and press Compare.".to_string()
            } else if st.diff.entries.is_empty() {
                "The schemas are alike.".to_string()
            } else {
                format!(
                    "{n} of {} difference(s) ticked.{}",
                    st.diff.entries.len(),
                    if m.up.dangerous() {
                        " The script loses data."
                    } else {
                        ""
                    }
                )
            };
            (
                format!("{head}{}{tail}", body(&m.up)),
                body(&m.down),
                summary,
            )
        };
        if let Some(m) = app.get_mut::<Memo>(self.up) {
            m.set_text(&up);
        }
        if let Some(m) = app.get_mut::<Memo>(self.down) {
            m.set_text(&down);
        }
        if let Some(l) = app.get_mut::<Label>(self.summary) {
            l.set_caption(summary);
        }
    }

    pub fn check_all(&self, app: &mut App, on: bool) {
        for c in self.state.borrow_mut().checked.iter_mut() {
            *c = on;
        }
        self.refresh(app);
    }

    /// The ticked changes as versioned migration files.
    fn export_files(&self, app: &mut App) {
        let (m, d, name) = {
            let st = self.state.borrow();
            (
                st.migration(),
                st.target_dialect(),
                st.target
                    .as_ref()
                    .map_or_else(String::new, |t| t.name.clone()),
            )
        };
        if m.up.statements.is_empty() {
            app.show_message("Compare first, and tick the differences to write.");
            return;
        }
        crate::designer::ide::features::dbmodel::dialogs::export_migration(
            app,
            d,
            &format!("Match {name}"),
            &m,
        );
    }

    fn show_reverse(&self, app: &mut App) {
        let m = self.state.borrow().migration();
        script::preview(app, "Reverse script", None, &m.down);
    }

    /// Apply to Target: the preview, then the run, then the comparison again.
    pub fn apply(&self, app: &mut App) {
        let (target, m) = {
            let st = self.state.borrow();
            (st.target.clone(), st.migration())
        };
        let Some(t) = target else {
            app.show_message("Compare first.");
            return;
        };
        if m.up.statements.is_empty() {
            app.show_message("Nothing is ticked.");
            return;
        }
        if t.read_only {
            app.show_message(
                &crate::designer::ide::features::dbexplorer::guard::read_only_text(
                    &t.name,
                    "Applying the changes",
                ),
            );
            return;
        }
        if script::preview(app, &format!("Apply to {}", t.name), Some(&t.name), &m.up)
            != Choice::Apply
        {
            return;
        }
        let dialect = script::dialect_of(t.spec.engine);
        match script::run(app, &t.spec, dialect, &m.up) {
            Ok(r) if r.done => {
                let ide = self.ide;
                let note = script::report_text(&r);
                with_feature::<DbDesignerFeature, _>(app, ide, |f, ide, app| {
                    f.reload(ide, app, &t.name);
                    ide.set_status(
                        app,
                        format!("{}: the migration was applied. {note}", t.name),
                    );
                });
                self.compare(app);
            }
            Ok(r) => app.show_message(&script::report_text(&r)),
            Err(e) => app.show_message(&format!("The script could not be run: {e}")),
        }
    }
}

/// A snapshot file (`ErdFile` JSON, as Save Snapshot or a data module's diagram makes it).
fn pick_snapshot(app: &mut App) -> Option<Source> {
    let mut name = String::new();
    if !ccl::dialogs::prompt_for_file_name(
        app,
        &mut name,
        "Schema snapshot (*.json)|*.json|All files (*.*)|*.*",
        "json",
        "Open Schema Snapshot",
        "",
        false,
    ) {
        return None;
    }
    if let Ok(m) =
        crate::designer::ide::features::dbmodel::file::ModelFile::load(std::path::Path::new(&name))
    {
        return Some(model_source(&m));
    }
    match ErdFile::load(std::path::Path::new(&name)) {
        Ok(f) => match f.schema {
            Some(s) => Some(Source {
                name: format!(
                    "snapshot: {}",
                    std::path::Path::new(&name)
                        .file_name()
                        .map_or(name.clone(), |n| n.to_string_lossy().into_owned())
                ),
                schema: s.schema(),
                dialect: Dialect::Generic,
                objects: None,
                defs: None,
            }),
            None => {
                app.show_message(&format!("{name} holds no schema snapshot."));
                None
            }
        },
        Err(e) => {
            app.show_message(&format!("{name} could not be read: {e}"));
            None
        }
    }
}

/// A model file as the source of a comparison.
pub fn model_source(m: &crate::designer::ide::features::dbmodel::file::ModelFile) -> Source {
    let defs = m.table_defs();
    let mut schema = Schema {
        tables: defs.iter().map(ddl::TableDef::to_info).collect(),
    };
    schema
        .tables
        .extend(m.views.iter().map(|v| ccl::db::schema::TableInfo {
            schema: v.schema.clone(),
            name: v.name.clone(),
            kind: ccl::db::schema::TableKind::View,
            ..Default::default()
        }));
    Source {
        name: format!("snapshot: model {}", m.name),
        schema,
        dialect: m.dialect(),
        objects: Some(m.objects()),
        defs: Some(defs),
    }
}

/// Shows the dialog on `target` against the model `m`, compared at once.
pub fn run_with_model(
    app: &mut App,
    ide: ComponentId,
    target: Option<&str>,
    m: &crate::designer::ide::features::dbmodel::file::ModelFile,
) {
    let names = with_feature::<super::DbExplorerFeature, _>(app, ide, |f, _, _| {
        f.definitions()
            .into_iter()
            .map(|(d, _)| d.name)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if names.is_empty() {
        app.show_message("There are no connections in the Database Explorer: add one first.");
        return;
    }
    let d = CompareDialog::new(app, ide, &names, target);
    d.state.borrow_mut().source = Some(model_source(m));
    if let Some(c) = app.get_mut::<ComboBox>(d.source) {
        c.set_text(SNAPSHOT_ITEM);
    }
    d.compare(app);
    app.sync();
    app.show_modal(d.form);
    app.destroy(d.form);
}

/// Shows the dialog modally.
pub fn run(app: &mut App, ide: ComponentId, target: Option<&str>) {
    let names = with_feature::<super::DbExplorerFeature, _>(app, ide, |f, _, _| {
        f.definitions()
            .into_iter()
            .map(|(d, _)| d.name)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if names.is_empty() {
        app.show_message("There are no connections in the Database Explorer: add one first.");
        return;
    }
    let d = CompareDialog::new(app, ide, &names, target);
    d.refresh(app);
    app.sync();
    app.show_modal(d.form);
    app.destroy(d.form);
}
