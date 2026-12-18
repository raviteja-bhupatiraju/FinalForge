//! The plan window: the plan as a graph (boxes heat-colored by their share of the time, warning
//! marks on full scans and bad estimates), the same plan as an outline, the selected operator's
//! facts, and the warnings with the index they suggest.  Zoom, pan, collapse, save, copy, and
//! compare with another plan.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::comctrls::{NodeId, TreeView};
use ccl::component::ComponentId;
use ccl::controls::ControlAccess;
use ccl::graphview::{GraphNodeArgs, GraphSelectArgs, GraphView};
use ccl::stdctrls::Memo;
use ccl::types::*;

use super::graph::{PlanGraph, configure, heat_rgb, severity_rgb, worst};
use crate::designer::ide::features::datatools::common::file_name;
use crate::designer::ide::features::dbdesigner::ui;
use crate::designer::ide::iconbar::{self, SEP, tool};
use crate::sqltools::plan::{Metric, Plan, PlanNode, Severity, figures};

/// Shared state of the plan window.
pub struct Win {
    pub graph: Rc<RefCell<PlanGraph>>,
    /// The `GraphView` control.
    pub graph_id: ComponentId,
    pub tree_id: ComponentId,
    pub detail_id: ComponentId,
    /// Tree node of each plan node (by plan node id).
    pub tree_nodes: Vec<NodeId>,
    syncing: bool,
    pub recent: Vec<Plan>,
}

pub type Shared = Rc<RefCell<Win>>;

fn invalidate(app: &mut App, id: ComponentId) {
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().invalidate();
    }
}

fn set_memo(app: &mut App, id: ComponentId, text: &str) {
    if let Some(m) = app.get_mut::<Memo>(id) {
        m.set_text(text);
    }
}

/// What the detail pane says about one operator.
pub fn details_text(plan: &Plan, n: &PlanNode) -> String {
    let mut s = format!("{}\n", n.title());
    let f = figures(n);
    if !f.trim().is_empty() {
        s.push_str(&format!("{}\n", f.trim()));
    }
    s.push('\n');
    let shares = plan.shares(Metric::Time);
    if let Some(sh) = shares.get(n.id) {
        let basis = if plan.has_times() {
            "time"
        } else if plan.flat().iter().any(|n| n.cost.is_some()) {
            "cost"
        } else if plan.has_measures() {
            "rows"
        } else {
            "work (a guess from the operators: the engine gives no figures)"
        };
        s.push_str(&format!("Share of the {basis}: {:.1}%\n", sh * 100.0));
    }
    if let (Some(e), Some(a)) = (n.est_rows, n.actual_rows)
        && e > 0.0
    {
        s.push_str(&format!(
            "Rows: estimated {}, found {} ({:.1}x)\n",
            crate::sqltools::plan::fmt_num(e),
            crate::sqltools::plan::fmt_num(a),
            a / e
        ));
    }
    if let Some(t) = n.time_ms {
        s.push_str(&format!(
            "Time with children: {}\n",
            crate::sqltools::plan::fmt_ms(t)
        ));
    }
    if let Some(t) = n.self_ms {
        s.push_str(&format!(
            "Time of the operator: {}\n",
            crate::sqltools::plan::fmt_ms(t)
        ));
    }
    if !n.props.is_empty() {
        s.push_str("\nDetails\n");
        for (k, v) in &n.props {
            s.push_str(&format!("  {k}: {v}\n"));
        }
    }
    if !n.warnings.is_empty() {
        s.push_str("\nWarnings\n");
        for w in &n.warnings {
            s.push_str(&format!("  [{}] {}\n", sev_word(w.severity), w.text));
            if let Some(fix) = &w.suggestion {
                s.push_str(&format!("      Suggestion: {fix}\n"));
            }
        }
    }
    s
}

pub fn sev_word(s: Severity) -> &'static str {
    match s {
        Severity::Info => "note",
        Severity::Warn => "warning",
        Severity::Bad => "problem",
    }
}

/// The warnings of the whole plan, worst first.
pub fn notes_text(plan: &Plan) -> String {
    let mut s = format!(
        "{} plan{}  {}\n",
        plan.engine,
        if plan.analyzed {
            " (EXPLAIN ANALYZE)"
        } else {
            ""
        },
        plan.total_text()
    );
    let ids = plan.warned();
    if ids.is_empty() {
        s.push_str("No warnings: no full scan with a filter, no estimate far off.\n");
    }
    for id in ids {
        if let Some(n) = plan.node(id) {
            for w in &n.warnings {
                s.push_str(&format!(
                    "[{}] {}: {}\n",
                    sev_word(w.severity),
                    n.title(),
                    w.text
                ));
                if let Some(fix) = &w.suggestion {
                    s.push_str(&format!("      {fix}\n"));
                }
            }
        }
    }
    s
}

/// The index statements the plan suggests, one a line.
pub fn suggestions(plan: &Plan) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in plan.flat() {
        for w in &n.warnings {
            if let Some(s) = &w.suggestion
                && s.starts_with("CREATE")
                && !out.contains(s)
            {
                out.push(s.clone());
            }
        }
    }
    out
}

fn fill_tree(app: &mut App, st: &Shared) {
    let (tid, plan, shares) = {
        let s = st.borrow();
        let g = s.graph.borrow();
        (s.tree_id, g.plan.clone(), g.shares.clone())
    };
    let mut nodes: Vec<NodeId> = vec![NodeId::default(); plan.flat().len()];
    if let Some(tv) = app.get_mut::<TreeView>(tid) {
        tv.items_mut().clear();
        fn add(
            tv: &mut TreeView,
            parent: Option<NodeId>,
            n: &PlanNode,
            shares: &[f64],
            nodes: &mut Vec<NodeId>,
        ) {
            let share = shares.get(n.id).copied().unwrap_or(0.0);
            let id = tv.items_mut().add(
                parent,
                format!("{:>4}  {}", super::graph::pct(share), n.title()),
            );
            if let Some(x) = tv.items_mut().get_mut(id) {
                x.data = n.id as u64;
                x.expanded = true;
                x.bold = share >= 0.25;
                let sev = worst(n);
                x.font_color = match (sev, share) {
                    (Some(s), _) if s >= Severity::Warn => {
                        let c = severity_rgb(s);
                        Some(Color::Rgb(c.0, c.1, c.2))
                    }
                    (_, sh) if sh >= 0.25 => {
                        let c = heat_rgb(1.0);
                        Some(Color::Rgb(c.0 / 2, c.1 / 4, c.2 / 4))
                    }
                    _ => None,
                };
            }
            if n.id < nodes.len() {
                nodes[n.id] = id;
            }
            for c in &n.children {
                add(tv, Some(id), c, shares, nodes);
            }
        }
        add(tv, None, &plan.root, &shares, &mut nodes);
    }
    st.borrow_mut().tree_nodes = nodes;
}

/// Selects operator `id` everywhere: the graph, the outline and the detail pane.  With `size` the
/// graph scrolls to the operator.
pub fn select(
    app: &mut App,
    st: &Shared,
    id: Option<usize>,
    from_tree: bool,
    size: Option<(i32, i32)>,
) {
    let (gid, did, tid, text, tnode) = {
        let s = st.borrow();
        let mut g = s.graph.borrow_mut();
        g.selected = id;
        let text = match id.and_then(|i| g.plan.node(i)) {
            Some(n) => details_text(&g.plan, n),
            None => notes_text(&g.plan),
        };
        (
            s.graph_id,
            s.detail_id,
            s.tree_id,
            text,
            id.and_then(|i| s.tree_nodes.get(i).copied()),
        )
    };
    set_memo(app, did, &text);
    app.with_taken_as::<GraphView, _>(gid, |app, g| {
        g.set_selected(&id.into_iter().collect::<Vec<_>>());
        if let (Some(i), Some(_)) = (id, size) {
            g.reveal(app, i);
        }
    });
    invalidate(app, gid);
    if !from_tree && let Some(node) = tnode {
        st.borrow_mut().syncing = true;
        app.with_taken_as::<TreeView, _>(tid, |app, tv| tv.select(app, Some(node)));
        st.borrow_mut().syncing = false;
    }
}

/// Hands the plan's boxes to the control again (after a fold, a new heat or marks) and lays them out;
/// the zoom and pan stay.
pub fn reload(app: &mut App, gid: ComponentId, view: &Rc<RefCell<PlanGraph>>) {
    app.with_taken_as::<GraphView, _>(gid, |app, g| {
        view.borrow().load(g);
        g.auto_layout(app, false);
    });
}

/// Zooms and pans the control so that the whole plan shows.
pub fn fit(app: &mut App, gid: ComponentId) {
    app.with_taken_as::<GraphView, _>(gid, |app, g| g.fit(app));
}

/// Zooms the control round its middle.
pub fn zoom(app: &mut App, gid: ComponentId, factor: f64) {
    app.with_taken_as::<GraphView, _>(gid, |_app, g| {
        let at = (g.ctl.width() as f64 / 2.0, g.ctl.height() as f64 / 2.0);
        g.zoom_at(factor, at);
    });
}

/// Told which operator is picked (`None`: the selection was cleared).
pub type Picked = Rc<dyn Fn(&mut App, Option<usize>)>;

/// A `GraphView` showing `view`: click selects (`picked` is told which operator, `None` when the
/// selection was cleared), drag pans, the wheel zooms, double-click folds a subtree.  Its id.
pub fn graph_pane(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    align: Align,
    size: i32,
    view: Rc<RefCell<PlanGraph>>,
    picked: Picked,
) -> ComponentId {
    let gv = app.create_control::<GraphView>(Some(form), parent);
    let id = gv.id();
    {
        let b = &mut app[gv];
        b.ctl_mut().set_align(align);
        match align {
            Align::Left | Align::Right => b.ctl_mut().set_width(size),
            Align::Top | Align::Bottom => b.ctl_mut().set_height(size),
            _ => {}
        }
        // (No hint of the control: the operator under the pointer floats its own full text; the tool bar's
        // buttons say the rest: click selects, drag pans, the wheel zooms, a double click folds.)
        b.ctl_mut().font_mut().size = 8;
        configure(b);
        view.borrow().load(b);
    }
    app.with_taken_as::<GraphView, _>(id, |app, g| g.auto_layout(app, false));
    {
        let p = picked.clone();
        app[gv]
            .on_select
            .set(move |app, _sender, a: &mut GraphSelectArgs| {
                let p = p.clone();
                let sel = usize::try_from(a.index).ok();
                let sid = _sender.base().id();
                app.defer_until_back(sid, move |app| p(app, sel));
            });
    }
    {
        let v = view.clone();
        app[gv]
            .on_node_dbl_click
            .set(move |app, sender, a: &mut GraphNodeArgs| {
                let Ok(n) = usize::try_from(a.index) else {
                    return;
                };
                {
                    let mut g = v.borrow_mut();
                    if !g.collapsed.remove(&n) {
                        let has_kids = g.plan.node(n).is_some_and(|nd| !nd.children.is_empty());
                        if has_kids {
                            g.collapsed.insert(n);
                        }
                    }
                }
                let sid = sender.base().id();
                let v = v.clone();
                app.defer_until_back(sid, move |app| reload(app, sid, &v));
            });
    }
    id
}

/// Opens the plan window (it is modal: the SQL editor goes on when it is closed).
pub fn show(app: &mut App, plan: Plan, recent: Vec<Plan>) {
    let title = format!(
        "Query Plan - {}{}",
        plan.engine,
        if plan.analyzed { " (analyzed)" } else { "" }
    );
    let f = ui::form(app, &title, 1400, 780);
    let top = ui::panel(app, f, f, Align::Top, 36);
    let bottom = ui::panel(app, f, f, Align::Bottom, 150);
    let notes = ui::memo(app, f, bottom, Align::Client, &notes_text(&plan));
    let tree = app.create_control::<TreeView>(Some(f), f);
    app[tree].set_align(Align::Left);
    app[tree].ctl.set_width(440);
    app[tree].set_read_only(true);
    let detail = ui::memo(app, f, f, Align::Right, "");
    if let Some(c) = app.control_mut(detail) {
        c.ctl_mut().set_width(300);
    }
    let _ = notes;

    let graph_cell: Rc<RefCell<PlanGraph>> = Rc::new(RefCell::new(PlanGraph::new(plan.clone())));
    let st: Shared = Rc::new(RefCell::new(Win {
        graph: graph_cell.clone(),
        graph_id: f,
        tree_id: tree.id(),
        detail_id: detail,
        tree_nodes: Vec::new(),
        syncing: false,
        recent,
    }));
    let picked: Picked = {
        let st = st.clone();
        Rc::new(move |app, id| select(app, &st, id, false, None))
    };
    let gid = graph_pane(app, f, f, Align::Client, 0, graph_cell.clone(), picked);
    st.borrow_mut().graph_id = gid;
    fill_tree(app, &st);
    {
        let st = st.clone();
        app[tree]
            .on_change
            .set(move |app, sender, a: &mut ccl::comctrls::TreeNodeArgs| {
                if st.borrow().syncing {
                    return;
                }
                let tid = sender.base().id();
                let Some(node) = a.node else { return };
                let data = app
                    .get::<TreeView>(tid)
                    .and_then(|t| t.items().get(node).map(|n| n.data));
                if let Some(d) = data {
                    let st = st.clone();
                    app.defer_until_back(tid, move |app| {
                        select(app, &st, Some(d as usize), true, None)
                    });
                }
            });
    }

    // The icon bar.
    let items = vec![
        tool("fit", "scan", "Fit", "", "Fit the whole plan into the window"),
        tool("zoom_in", "zoom-in", "Zoom in", "", "Make the boxes bigger (or use the mouse wheel)"),
        tool("zoom_out", "zoom-out", "Zoom out", "", "Make the boxes smaller (or use the mouse wheel)"),
        SEP,
        tool("heat_time", "timer", "Heat by time", "", "Color the boxes by the share of the run time (the cost when the plan was not analyzed)").toggle(),
        tool("heat_cost", "coins", "Heat by cost", "", "Color the boxes by the optimizer's cost").toggle(),
        tool("heat_rows", "rows-3", "Heat by rows", "", "Color the boxes by the number of rows they handle").toggle(),
        SEP,
        tool("unfold", "chevrons-up-down", "Unfold all", "", "Show every operator again"),
        tool("fold", "chevrons-down-up", "Fold all", "", "Fold every subtree into its top operator"),
        tool("next_warning", "triangle-alert", "Next warning", "", "Go to the next operator with a warning"),
        SEP,
        tool("copy", "copy", "Copy as text", "", "Copy the plan as indented text"),
        tool("copy_fix", "wand-sparkles", "Copy suggestions", "", "Copy the CREATE INDEX statements the plan suggests"),
        tool("save", "save", "Save the plan", "", "Save the plan as a file to compare it later"),
        tool("compare", "git-compare-arrows", "Compare", "", "Compare this plan side by side with the previous plan or a saved one"),
    ];
    let bar = iconbar::icon_bar(app, f, top, "DbPlan", items);
    bar.place(app, Rect::bounds(4, 3, bar.width, 30));
    bar.set_down(app, "heat_time", true);

    let redraw = {
        let st = st.clone();
        Rc::new(move |app: &mut App| {
            let (id, graph) = (st.borrow().graph_id, st.borrow().graph.clone());
            reload(app, id, &graph);
            fill_tree(app, &st);
            let sel = st.borrow().graph.borrow().selected;
            select(app, &st, sel, false, None);
            invalidate(app, id);
        })
    };
    {
        let st2 = st.clone();
        bar.on(app, "fit", move |app| {
            let id = st2.borrow().graph_id;
            fit(app, id);
        });
        let st2 = st.clone();
        bar.on(app, "zoom_in", move |app| {
            let id = st2.borrow().graph_id;
            zoom(app, id, 1.25);
        });
        let st2 = st.clone();
        bar.on(app, "zoom_out", move |app| {
            let id = st2.borrow().graph_id;
            zoom(app, id, 0.8);
        });
    }
    for (name, metric) in [
        ("heat_time", Metric::Time),
        ("heat_cost", Metric::Cost),
        ("heat_rows", Metric::Rows),
    ] {
        let (g, st2, bar2) = (graph_cell.clone(), st.clone(), bar.clone());
        let redraw = redraw.clone();
        bar.on(app, name, move |app| {
            g.borrow_mut().set_metric(metric);
            for n in ["heat_time", "heat_cost", "heat_rows"] {
                bar2.set_down(app, n, n == name);
            }
            let _ = &st2;
            redraw(app);
        });
    }
    {
        let redraw2 = redraw.clone();
        let (g, redraw) = (graph_cell.clone(), redraw.clone());
        bar.on(app, "unfold", move |app| {
            g.borrow_mut().collapsed.clear();
            g.borrow_mut().refresh();
            redraw(app);
        });
        let (g, redraw) = (graph_cell.clone(), redraw2);
        bar.on(app, "fold", move |app| {
            {
                let mut v = g.borrow_mut();
                let ids: Vec<usize> = v
                    .plan
                    .flat()
                    .iter()
                    .filter(|n| !n.children.is_empty() && n.id != 0)
                    .map(|n| n.id)
                    .collect();
                // Fold the top operator's children: the first level stays visible.
                let top: Vec<usize> = v
                    .plan
                    .root
                    .children
                    .iter()
                    .filter(|c| !c.children.is_empty())
                    .map(|c| c.id)
                    .collect();
                v.collapsed = if top.is_empty() {
                    ids.into_iter().collect()
                } else {
                    top.into_iter().collect()
                };
                v.refresh();
            }
            redraw(app);
        });
        let (g, st2) = (graph_cell.clone(), st.clone());
        bar.on(app, "next_warning", move |app| {
            let (sel, warned) = {
                let v = g.borrow();
                (v.selected, v.plan.warned())
            };
            if warned.is_empty() {
                return;
            }
            let mut ordered = warned.clone();
            ordered.sort();
            let next = match sel {
                Some(s) => ordered
                    .iter()
                    .copied()
                    .find(|w| *w > s)
                    .unwrap_or(ordered[0]),
                None => ordered[0],
            };
            let (w, h) = {
                let id = st2.borrow().graph_id;
                app.control(id)
                    .map_or((800, 500), |c| (c.ctl().width(), c.ctl().height()))
            };
            select(app, &st2, Some(next), false, Some((w, h)));
        });
    }
    {
        let g = graph_cell.clone();
        bar.on(app, "copy", move |app| {
            let t = g.borrow().plan.to_text();
            app.set_clipboard_text(&t);
        });
        let g = graph_cell.clone();
        bar.on(app, "copy_fix", move |app| {
            let s = suggestions(&g.borrow().plan);
            if s.is_empty() {
                app.show_message("The plan suggests no index.");
            } else {
                app.set_clipboard_text(&s.join("\n"));
            }
        });
        let g = graph_cell.clone();
        bar.on(app, "save", move |app| {
            let json = g.borrow().plan.to_json();
            if let Some(n) = file_name(
                app,
                "plan.json",
                "Query plan (*.json)|*.json|All files (*.*)|*.*",
                "json",
                "Save the plan",
                true,
            ) && let Err(e) = std::fs::write(&n, json)
            {
                app.show_message(&format!("{n}: {e}"));
            }
        });
        let (g, st2) = (graph_cell.clone(), st.clone());
        bar.on(app, "compare", move |app| {
            let (recent, current) = (st2.borrow().recent.clone(), g.borrow().plan.clone());
            let other = choose_other(app, &recent, &current);
            if let Some(b) = other {
                let a = g.borrow().plan.clone();
                super::compare::show(app, a, b);
            }
        });
    }
    // The window first shows the whole plan.
    app.sync();
    fit(app, gid);
    select(app, &st, None, false, None);
    app.show_modal(f);
    app.destroy(f);
}

/// A second plan to compare with: the one before this one, or a saved file.
pub fn choose_other(app: &mut App, recent: &[Plan], current: &Plan) -> Option<Plan> {
    use ccl::types::{ModalResult, MsgDlgBtn, MsgDlgButtons, MsgDlgType};
    let previous = recent
        .iter()
        .rev()
        .find(|p| {
            p.sql != current.sql
                || p.analyzed != current.analyzed
                || p.to_json() != current.to_json()
        })
        .cloned();
    if let Some(prev) = previous {
        let what: String = prev
            .sql
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(80)
            .collect();
        let msg = format!(
            "Compare with the previous plan ({} {}{})?\n\nYes: the previous plan.\nNo: a plan saved in a file.",
            prev.engine,
            if prev.analyzed { "analyzed " } else { "" },
            if what.is_empty() {
                String::new()
            } else {
                format!(": {what}")
            }
        );
        match app.message_dlg(
            "Compare plans",
            &msg,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        ) {
            ModalResult::Yes => return Some(prev),
            ModalResult::No => {}
            _ => return None,
        }
    }
    let n = file_name(
        app,
        "",
        "Query plan (*.json)|*.json|All files (*.*)|*.*",
        "json",
        "Open a saved plan",
        false,
    )?;
    match std::fs::read_to_string(&n)
        .map_err(|e| e.to_string())
        .and_then(|t| Plan::from_json(&t))
    {
        Ok(p) => Some(p),
        Err(e) => {
            app.show_message(&format!("{n}: {e}"));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::plan_parse::parse_pg_json;
    use ccl::forms::Form;
    use ccl::messages::{Message, MouseArgs};

    fn click(x: i32, y: i32) -> MouseArgs {
        MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y,
        }
    }

    #[test]
    fn the_graph_pane_selects_folds_and_follows_the_view() {
        let plan = parse_pg_json(include_str!(
            "../../../../../tests/fixtures/plans/pg_join_analyze.json"
        ))
        .unwrap();
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        app.control_mut(f.id())
            .unwrap()
            .ctl_mut()
            .set_size(900, 600);
        let view: Rc<RefCell<PlanGraph>> = Rc::new(RefCell::new(PlanGraph::new(plan)));
        let log: Rc<RefCell<Vec<Option<usize>>>> = Rc::default();
        let (l2, v2) = (log.clone(), view.clone());
        // What the plan window does with a pick: remember it (so that a reload keeps it).
        let picked: Picked = Rc::new(move |_, i| {
            v2.borrow_mut().selected = i;
            l2.borrow_mut().push(i);
        });
        let id = graph_pane(
            &mut app,
            f.id(),
            f.id(),
            Align::Client,
            0,
            view.clone(),
            picked,
        );
        app.show_form(f);
        app.pump(1);
        fit(&mut app, id);
        let rect = |app: &App, i: usize| app.get::<GraphView>(id).unwrap().node_screen_rect(app, i);
        // Every box shows, fitted into the window.
        for i in 0..6 {
            let r = rect(&app, i).unwrap_or_else(|| panic!("box {i}"));
            assert!(
                r.left >= 0 && r.right <= 900 && r.bottom <= 600,
                "{i}: {r:?}"
            );
        }
        // A click on the join selects it, and the outline is told.
        let r = rect(&app, 2).unwrap();
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        app.dispatch(id, Message::MouseDown(click(x, y)));
        app.dispatch(id, Message::MouseUp(click(x, y)));
        app.pump(1);
        assert_eq!(log.borrow().as_slice(), [Some(2)]);
        // Boxes are not dragged.
        app.dispatch(id, Message::MouseDown(click(x, y)));
        app.dispatch(
            id,
            Message::MouseMove(ccl::messages::MouseMoveArgs {
                shift: ShiftState::empty(),
                x: x + 40,
                y,
            }),
        );
        app.dispatch(id, Message::MouseUp(click(x + 40, y)));
        assert_eq!(rect(&app, 2), Some(r));
        // A double click folds the subtree and the graph lays out again.
        app.dispatch(id, Message::MouseDown(click(x, y)));
        app.dispatch(id, Message::DblClick);
        app.dispatch(id, Message::MouseUp(click(x, y)));
        app.pump(1);
        assert!(view.borrow().collapsed.contains(&2));
        assert!(
            rect(&app, 3).is_none() && rect(&app, 5).is_none(),
            "the children are hidden"
        );
        assert!(rect(&app, 2).is_some());
        // Again: unfolded (the layout moved the box, so aim again).
        let r = rect(&app, 2).unwrap();
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        app.dispatch(id, Message::MouseDown(click(x, y)));
        app.dispatch(id, Message::DblClick);
        app.dispatch(id, Message::MouseUp(click(x, y)));
        app.pump(1);
        assert!(view.borrow().collapsed.is_empty() && rect(&app, 5).is_some());
        // Empty space clears the selection.
        app.dispatch(id, Message::MouseDown(click(2, 590)));
        app.dispatch(id, Message::MouseUp(click(2, 590)));
        app.pump(1);
        assert_eq!(log.borrow().last(), Some(&None));
        // The wheel zooms.
        let z = app.get::<GraphView>(id).unwrap().zoom();
        zoom(&mut app, id, 1.25);
        assert!(app.get::<GraphView>(id).unwrap().zoom() > z);
    }
}
