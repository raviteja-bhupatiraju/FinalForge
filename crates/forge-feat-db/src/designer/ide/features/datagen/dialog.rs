//! The test data generator window: the tables of a connection with their row counts, the columns
//! of the selected table with how each is made, a preview, a check of the plan, and the run (one
//! transaction, progress, cancel, or a trial that is rolled back).  The profile is saved to a file
//! and loaded again.  The engine is [`crate::dbdata::mockset`].

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::schema::{Schema, TableKind};
use ccl::grids::StringGrid;
use ccl::stdctrls::{CheckBox, Memo};
use ccl::types::*;

use super::settings;
use crate::dbdata::mock::{self, Dist, Gen};
use crate::dbdata::mockset::{self, GenProfile, plan_order};
use crate::dbdata::{CANCELLED, Db};
use crate::designer::ide::features::datatools::common::{
    ProgressWindow, file_name, grouped, runner_for, text_of,
};
use crate::designer::ide::features::datatools::wizards::Conn;
use crate::designer::ide::features::dbdesigner::ui::{self, Col};
use crate::designer::ide::features::dbexplorer::{DbExplorerFeature, guard};
use crate::designer::ide::features::with_feature;
use crate::designer::ide::iconbar::{self, SEP, tool};
use crate::sqltools::ddl::TableDef;

struct Model {
    profile: GenProfile,
    defs: Vec<TableDef>,
    selected: usize,
}

type Shared = Rc<RefCell<Model>>;

struct Ids {
    tables: ComponentId,
    columns: ComponentId,
    memo: ComponentId,
    seed: ComponentId,
    rows_all: ComponentId,
    trial: ComponentId,
    status: ComponentId,
}

fn say(app: &mut App, id: ComponentId, text: &str) {
    if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(id) {
        l.set_caption(text.to_string());
    }
}

fn memo(app: &mut App, id: ComponentId, text: &str) {
    if let Some(m) = app.get_mut::<Memo>(id) {
        m.set_text(text);
    }
}

fn captions() -> Vec<String> {
    mockset::captions()
        .into_iter()
        .chain(std::iter::once(Gen::Parent { fk: 0 }.caption().to_string()))
        .collect()
}

/// The tables grid from the model.
fn fill_tables(app: &mut App, ids: &Ids, m: &Shared) {
    let order = plan_order(&m.borrow().profile).ok();
    let mm = m.borrow();
    if let Some(g) = app.get_mut::<StringGrid>(ids.tables) {
        g.set_row_count(mm.profile.tables.len() + 1);
        g.set_fixed_rows(1);
        for (i, t) in mm.profile.tables.iter().enumerate() {
            g.set_cell(0, i + 1, if t.enabled { "1" } else { "0" });
            g.set_cell(1, i + 1, t.table.clone());
            g.set_cell(2, i + 1, t.rows.to_string());
            let pos = order
                .as_ref()
                .and_then(|o| o.tables.iter().position(|x| *x == i))
                .map(|p| (p + 1).to_string())
                .unwrap_or_default();
            g.set_cell(3, i + 1, if t.enabled { pos } else { String::new() });
        }
    }
}

/// The columns grid from the selected table.
fn fill_columns(app: &mut App, ids: &Ids, m: &Shared) {
    let mm = m.borrow();
    let Some(plan) = mm.profile.tables.get(mm.selected) else {
        return;
    };
    let def = mm.defs.get(mm.selected);
    if let Some(g) = app.get_mut::<StringGrid>(ids.columns) {
        g.set_row_count(plan.columns.len() + 1);
        g.set_fixed_rows(1);
        if let Some(col) = g.columns_mut().get_mut(2) {
            col.pick_list = captions();
        }
        for (i, c) in plan.columns.iter().enumerate() {
            g.set_cell(0, i + 1, c.name.clone());
            g.set_cell(
                1,
                i + 1,
                def.and_then(|d| d.column(&c.name))
                    .map(|c| c.data_type.clone())
                    .unwrap_or_default(),
            );
            g.set_cell(2, i + 1, c.how.caption().to_string());
            let detail = match &c.how {
                Gen::Parent { fk } => plan
                    .fks
                    .get(*fk)
                    .map(|f| {
                        format!(
                            "{}({}){}",
                            f.parent_table,
                            f.parent_columns.join(", "),
                            if f.dist == Dist::Uniform {
                                String::new()
                            } else {
                                format!(" {}", f.dist.caption())
                            }
                        )
                    })
                    .unwrap_or_default(),
                other => settings::describe(other),
            };
            g.set_cell(3, i + 1, detail);
            g.set_cell(
                4,
                i + 1,
                format!("{}", (c.null_rate * 100.0).round() as i64),
            );
            g.set_cell(5, i + 1, if c.unique { "1" } else { "0" });
        }
    }
}

/// Reads both grids back into the model; the first problem of the settings text, if any.
fn collect(app: &mut App, ids: &Ids, m: &Shared) -> Result<(), String> {
    let mut problem = None;
    if let Some(g) = app.get::<StringGrid>(ids.tables) {
        let mut mm = m.borrow_mut();
        for (i, t) in mm.profile.tables.iter_mut().enumerate() {
            t.enabled = g.cell(0, i + 1) == "1";
            t.rows = g
                .cell(2, i + 1)
                .trim()
                .replace(',', "")
                .parse()
                .unwrap_or(t.rows);
        }
    }
    if let Some(g) = app.get::<StringGrid>(ids.columns) {
        let mut mm = m.borrow_mut();
        let sel = mm.selected;
        if let Some(plan) = mm.profile.tables.get_mut(sel)
            && g.row_count() == plan.columns.len() + 1
        {
            for i in 0..plan.columns.len() {
                let c = &mut plan.columns[i];
                c.how = mock::gen_by_caption(g.cell(2, i + 1), &c.how);
                let text = g.cell(3, i + 1).to_string();
                match &c.how {
                    Gen::Parent { fk } => {
                        let fk = *fk;
                        if let Some(f) = plan.fks.get_mut(fk) {
                            let lower = text.to_ascii_lowercase();
                            if let Some(d) = Dist::ALL
                                .iter()
                                .copied()
                                .find(|d| lower.contains(d.caption()))
                            {
                                f.dist = d;
                            } else if lower.contains(')')
                                && !lower.contains(&f.parent_table.to_ascii_lowercase())
                            {
                                problem.get_or_insert(format!("{}: a foreign key takes only uniform, skewed, normal or exponential", plan.columns[i].name));
                            }
                        }
                    }
                    _ => {
                        if let Err(e) = settings::apply(&mut c.how, &text) {
                            problem.get_or_insert(format!("{}: {e}", c.name));
                        }
                    }
                }
                let c = &mut plan.columns[i];
                c.null_rate = (g
                    .cell(4, i + 1)
                    .trim()
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .unwrap_or(0.0)
                    / 100.0)
                    .clamp(0.0, 1.0);
                c.unique = g.cell(5, i + 1) == "1";
            }
        }
    }
    let seed = text_of(app, ids.seed).trim().parse().unwrap_or(1);
    let trial = app.get::<CheckBox>(ids.trial).is_some_and(|c| c.checked());
    let mut mm = m.borrow_mut();
    mm.profile.seed = seed;
    mm.profile.commit = !trial;
    problem.map_or(Ok(()), Err)
}

fn preview_text(p: &mockset::Preview, n: usize) -> String {
    let mut s = p.columns.join(" | ") + "\n";
    for r in p.rows.iter().take(n) {
        s.push_str(
            &r.iter()
                .map(|c| c.shown().to_string())
                .collect::<Vec<_>>()
                .join(" | "),
        );
        s.push('\n');
    }
    for note in &p.notes {
        s.push_str(&format!("note: {note}\n"));
    }
    s
}

/// Reads the schema and the constraints, and makes the first profile.
fn start(
    app: &mut App,
    conn: &Conn,
    schema: &Schema,
) -> Result<(GenProfile, Vec<TableDef>), String> {
    let mut db = runner_for(app, &conn.spec)?;
    let infos: Vec<TableDef> = mockset::defs_of(
        &schema
            .tables
            .iter()
            .filter(|t| t.kind == TableKind::Table)
            .collect::<Vec<_>>(),
    );
    if infos.is_empty() {
        return Err("The connection holds no table.".into());
    }
    let defs = mockset::load_defs(&mut db, &infos);
    let mut profile = GenProfile::infer(&defs, 100, 1);
    let enums = mockset::read_pg_enums(&mut db);
    mockset::refine(&mut profile, &defs, &enums);
    Ok((profile, defs))
}

pub fn open(app: &mut App, me: ComponentId, conn: Conn, schema: Schema, preselect: Option<String>) {
    let (profile, defs) = match start(app, &conn, &schema) {
        Ok(v) => v,
        Err(e) => return app.show_message(&e),
    };
    let model: Shared = Rc::new(RefCell::new(Model {
        profile,
        defs,
        selected: 0,
    }));
    if let Some(name) = preselect {
        let mut mm = model.borrow_mut();
        // The selected table and the tables it needs (its parents) are on, the others off.
        for t in mm.profile.tables.iter_mut() {
            t.enabled = false;
        }
        let mut todo = vec![name.clone()];
        while let Some(n) = todo.pop() {
            let Some(i) = mm
                .profile
                .tables
                .iter()
                .position(|t| mockset::same_table(&t.table, &n))
            else {
                continue;
            };
            if mm.profile.tables[i].enabled {
                continue;
            }
            mm.profile.tables[i].enabled = true;
            let parents: Vec<String> = mm.profile.tables[i]
                .fks
                .iter()
                .map(|f| f.parent_table.clone())
                .collect();
            todo.extend(parents);
        }
        if let Some(i) = mm
            .profile
            .tables
            .iter()
            .position(|t| mockset::same_table(&t.table, &name))
        {
            mm.selected = i;
        }
    }

    let f = ui::form(
        app,
        &format!("Generate Test Data - {}", conn.name),
        1120,
        760,
    );
    let top = ui::panel(app, f, f, Align::Top, 74);
    let bottom = ui::panel(app, f, f, Align::Bottom, 190);
    let memo_id = ui::memo(
        app,
        f,
        bottom,
        Align::Client,
        "Pick the tables and how many rows each gets. The tables are filled parents first, so every foreign key points at a row that exists.\nPreview shows the first rows of the selected table; Check looks for problems; Generate runs everything in one transaction.",
    );
    let left = ui::panel(app, f, f, Align::Left, 400);
    let tables = ui::grid(
        app,
        f,
        left,
        &[
            Col::check("Use", 44),
            Col {
                title: "Table",
                width: 190,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col::text("Rows", 72),
            Col {
                title: "Order",
                width: 56,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
        ],
    );
    let columns = ui::grid(
        app,
        f,
        f,
        &[
            Col {
                title: "Column",
                width: 140,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col {
                title: "Type",
                width: 110,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col::text("Made as", 190),
            Col::text("Settings", 220),
            Col::text("NULL %", 60),
            Col::check("Unique", 56),
        ],
    );
    let seed = ui::edit(
        app,
        f,
        top,
        &model.borrow().profile.seed.to_string(),
        640,
        42,
        90,
    );
    ui::label(app, f, top, "Seed:", 596, 46, 44);
    let rows_all = ui::edit(app, f, top, "100", 330, 42, 70);
    ui::label(app, f, top, "Rows for every table:", 190, 46, 140);
    let trial = ui::check(
        app,
        f,
        top,
        "Trial run (roll back at the end)",
        780,
        44,
        240,
    );
    let status = ui::label(app, f, top, "", 12, 46, 170);
    let ids = Rc::new(Ids {
        tables,
        columns,
        memo: memo_id,
        seed,
        rows_all,
        trial,
        status,
    });

    let items = vec![
        tool(
            "open",
            "folder-open",
            "Load profile",
            "",
            "Load a saved generation profile (the choices for every table)",
        ),
        tool(
            "save",
            "save",
            "Save profile",
            "",
            "Save the choices for every table to a file, to generate the same data again",
        ),
        SEP,
        tool(
            "all_on",
            "list-checks",
            "All tables",
            "",
            "Generate data for every table",
        ),
        tool(
            "all_off",
            "list-x",
            "No tables",
            "",
            "Generate data for no table",
        ),
        tool(
            "set_rows",
            "equal",
            "Set rows",
            "",
            "Give every table the number of rows in the box",
        ),
        tool(
            "new_seed",
            "dices",
            "New seed",
            "",
            "Pick another seed: the same seed always makes the same rows",
        ),
        SEP,
        tool(
            "reguess",
            "wand-sparkles",
            "Suggest again",
            "",
            "Throw away the changes to the selected table and let the IDE guess again from its column names, types, keys and checks",
        ),
        tool(
            "preview",
            "eye",
            "Preview",
            "",
            "Show the first rows of the selected table, as they would be inserted",
        ),
        tool(
            "check",
            "shield-check",
            "Check",
            "",
            "Look for problems before generating: required columns left empty, unique columns with too few values, keys that cannot be filled",
        ),
        SEP,
        tool(
            "run",
            "play",
            "Generate",
            "",
            "Insert the rows, parents first, in one transaction (nothing stays if it fails or is canceled)",
        ),
    ];
    let bar = iconbar::icon_bar(app, f, top, "DataGen", items);
    bar.place(app, Rect::bounds(4, 4, bar.width, 30));

    app.sync();
    fill_tables(app, &ids, &model);
    fill_columns(app, &ids, &model);
    {
        let n = model.borrow().selected;
        app.with_taken_as::<StringGrid, _>(tables, |app, g| g.select(app, 1, n + 1));
    }

    // A new table selected: the columns of the old one are kept first.
    {
        let (model, ids) = (model.clone(), ids.clone());
        if let Some(g) = app.get_mut::<StringGrid>(tables) {
            g.on_select_cell.set(move |app, sender, a| {
                let sid = sender.base().id();
                let new = a.row.saturating_sub(1);
                let (model, ids) = (model.clone(), ids.clone());
                app.defer_until_back(sid, move |app| {
                    if new == model.borrow().selected || new >= model.borrow().profile.tables.len()
                    {
                        return;
                    }
                    if let Err(e) = collect(app, &ids, &model) {
                        say(app, ids.status, &e);
                    }
                    model.borrow_mut().selected = new;
                    fill_columns(app, &ids, &model);
                    fill_tables(app, &ids, &model);
                });
            });
        }
    }

    {
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "open", move |app| {
                let Some(n) = file_name(
                    app,
                    "",
                    "Generation profile (*.json)|*.json|All files (*.*)|*.*",
                    "json",
                    "Load a profile",
                    false,
                ) else {
                    return;
                };
                match GenProfile::load(std::path::Path::new(&n)) {
                    Ok(mut p) => {
                        let notes = {
                            let mm = model.borrow();
                            p.reconcile(&mm.defs)
                        };
                        {
                            let mut mm = model.borrow_mut();
                            mm.profile = p;
                            mm.selected = 0;
                        }
                        let seed = model.borrow().profile.seed.to_string();
                        if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(ids.seed) {
                            e.set_text(seed);
                        }
                        if let Some(c) = app.get_mut::<CheckBox>(ids.trial) {
                            c.set_checked(!model.borrow().profile.commit);
                        }
                        fill_tables(app, &ids, &model);
                        fill_columns(app, &ids, &model);
                        memo(
                            app,
                            ids.memo,
                            &if notes.is_empty() {
                                format!("Loaded {n}.")
                            } else {
                                format!(
                                    "Loaded {n}; the database changed since:\n{}",
                                    notes.join("\n")
                                )
                            },
                        );
                    }
                    Err(e) => memo(app, ids.memo, &e),
                }
            });
        }
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "save", move |app| {
                if let Err(e) = collect(app, &ids, &model) {
                    return memo(app, ids.memo, &e);
                }
                let Some(n) = file_name(
                    app,
                    "datagen.json",
                    "Generation profile (*.json)|*.json|All files (*.*)|*.*",
                    "json",
                    "Save the profile",
                    true,
                ) else {
                    return;
                };
                match model.borrow().profile.save(std::path::Path::new(&n)) {
                    Ok(()) => memo(
                        app,
                        ids.memo,
                        &format!("Saved {n}. Load it again to generate the same data."),
                    ),
                    Err(e) => memo(app, ids.memo, &e),
                }
            });
        }
    }
    for (name, on) in [("all_on", true), ("all_off", false)] {
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, name, move |app| {
                let _ = collect(app, &ids, &model);
                for t in model.borrow_mut().profile.tables.iter_mut() {
                    t.enabled = on;
                }
                fill_tables(app, &ids, &model);
            });
        }
    }
    {
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "set_rows", move |app| {
                let _ = collect(app, &ids, &model);
                let n: usize = text_of(app, ids.rows_all)
                    .trim()
                    .replace(',', "")
                    .parse()
                    .unwrap_or(0);
                if n == 0 {
                    return say(app, ids.status, "Say how many rows.");
                }
                for t in model.borrow_mut().profile.tables.iter_mut() {
                    t.rows = n;
                }
                fill_tables(app, &ids, &model);
            });
        }
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "new_seed", move |app| {
                let seed = crate::dbdata::util::uuid_v4()
                    .chars()
                    .filter(char::is_ascii_digit)
                    .take(6)
                    .collect::<String>();
                if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(ids.seed) {
                    e.set_text(if seed.is_empty() { "1".into() } else { seed });
                }
                let _ = &model;
            });
        }
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "reguess", move |app| {
                let _ = collect(app, &ids, &model);
                {
                    let mut mm = model.borrow_mut();
                    let sel = mm.selected;
                    let (rows, enabled) =
                        (mm.profile.tables[sel].rows, mm.profile.tables[sel].enabled);
                    let mut fresh = mockset::TablePlan::infer(&mm.defs[sel], rows);
                    fresh.enabled = enabled;
                    mm.profile.tables[sel] = fresh;
                }
                fill_columns(app, &ids, &model);
                memo(
                    app,
                    ids.memo,
                    "The selected table is guessed again from its definition.",
                );
            });
        }
    }
    {
        {
            let (model, ids, conn2) = (model.clone(), ids.clone(), conn.clone());
            bar.on(app, "preview", move |app| {
                if let Err(e) = collect(app, &ids, &model) {
                    return memo(app, ids.memo, &e);
                }
                let (profile, defs, sel) = {
                    let mm = model.borrow();
                    (mm.profile.clone(), mm.defs.clone(), mm.selected)
                };
                let mut db = runner_for(app, &conn2.spec).ok();
                let dbref: Option<&mut dyn Db> = db.as_mut().map(|d| d as &mut dyn Db);
                let text = match mockset::preview(&profile, &defs, sel, 12, dbref) {
                    Ok(p) => format!(
                        "First rows of {}  (seed {}):\n{}",
                        profile.tables[sel].table,
                        profile.seed,
                        preview_text(&p, 12)
                    ),
                    Err(e) => e,
                };
                memo(app, ids.memo, &text);
            });
        }
        {
            let (model, ids) = (model.clone(), ids.clone());
            bar.on(app, "check", move |app| {
                if let Err(e) = collect(app, &ids, &model) {
                    return memo(app, ids.memo, &e);
                }
                let found = {
                    let mm = model.borrow();
                    mockset::validate(&mm.profile, &mm.defs)
                };
                fill_tables(app, &ids, &model);
                memo(
                    app,
                    ids.memo,
                    &if found.is_empty() {
                        "No problem found.".to_string()
                    } else {
                        format!("{} thing(s) to look at:\n{}", found.len(), found.join("\n"))
                    },
                );
            });
        }
    }
    {
        {
            let (model, ids, conn2) = (model.clone(), ids.clone(), conn.clone());
            bar.on(app, "run", move |app| {
                if let Err(e) = collect(app, &ids, &model) {
                    return memo(app, ids.memo, &e);
                }
                let (profile, defs) = {
                    let mm = model.borrow();
                    (mm.profile.clone(), mm.defs.clone())
                };
                let order = match plan_order(&profile) {
                    Ok(o) => o,
                    Err(e) => return memo(app, ids.memo, &e),
                };
                if order.tables.is_empty() {
                    return say(app, ids.status, "Switch on at least one table.");
                }
                let total: usize = order.tables.iter().map(|&i| profile.tables[i].rows).sum();
                let found = mockset::validate(&profile, &defs);
                if let Err(e) = guard::writable(&conn2.def, "Generating test data") {
                    return memo(app, ids.memo, &e);
                }
                let mut ask = format!(
                    "{}Insert {} generated rows into {} table(s) on {}{}?",
                    guard::production_lead(&conn2.def),
                    grouped(total as u64),
                    order.tables.len(),
                    conn2.name,
                    if profile.commit {
                        ""
                    } else {
                        " (trial run: rolled back at the end)"
                    }
                );
                if !found.is_empty() {
                    ask.push_str(&format!(
                        "\n\nThings to look at:\n{}",
                        found.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
                    ));
                }
                if app.message_dlg(
                    "Generate data",
                    &ask,
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                ) != ModalResult::Yes
                {
                    return;
                }
                let mut db = match runner_for(app, &conn2.spec) {
                    Ok(d) => d,
                    Err(e) => return memo(app, ids.memo, &format!("Could not connect: {e}")),
                };
                let mut pw = ProgressWindow::open(app, "Generating");
                let r = mockset::run(&mut db, &profile, &defs, &mut |p| pw.update(app, p));
                pw.close(app);
                match r {
                    Ok(rep) => {
                        memo(app, ids.memo, &rep.summary());
                        if rep.committed {
                            let name = conn2.name.clone();
                            with_feature::<DbExplorerFeature, _>(app, me, move |f, ide, app| {
                                f.reload(ide, app, &name)
                            });
                        }
                    }
                    Err(e) if e == CANCELLED => {
                        memo(app, ids.memo, "Canceled: nothing was inserted.")
                    }
                    Err(e) => memo(
                        app,
                        ids.memo,
                        &format!("Not generated (nothing was inserted):\n{e}"),
                    ),
                }
            });
        }
    }
    let _ = (&ids.rows_all, &ids.status);
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}
