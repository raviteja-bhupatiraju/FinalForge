//! Two plans side by side: the graphs next to each other, the operators that match joined by
//! color (green: faster, red: slower, yellow: another index, blue: only in one of the plans),
//! clicking an operator selects its partner, and the differences in words below.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::graphview::GraphView;
use ccl::types::*;

use super::graph::PlanGraph;
use super::view::{Picked, fit, graph_pane, sev_word, zoom};
use crate::designer::ide::features::dbdesigner::ui;
use crate::designer::ide::iconbar::{self, SEP, tool};
use crate::sqltools::plan::{Plan, PlanDiff, compare, figures};

/// The mark color of a kind of change.
pub fn change_rgb(change: &str) -> Option<(u8, u8, u8)> {
    match change {
        "faster" => Some((186, 232, 188)),
        "slower" => Some((246, 172, 164)),
        "changed" => Some((255, 240, 168)),
        "only in A" | "only in B" => Some((190, 212, 246)),
        _ => None,
    }
}

/// The comparison as text: the summary, then one line per matched or lone operator.
pub fn diff_text(a: &Plan, b: &Plan, d: &PlanDiff) -> String {
    let mut s = String::from("Plan A: ");
    s.push_str(&format!(
        "{} {}\nPlan B: {} {}\n\n",
        a.engine,
        a.total_text(),
        b.engine,
        b.total_text()
    ));
    for line in &d.summary {
        s.push_str(&format!("* {line}\n"));
    }
    s.push('\n');
    for r in &d.rows {
        let pad = "  ".repeat(r.depth);
        match (r.a.and_then(|i| a.node(i)), r.b.and_then(|i| b.node(i))) {
            (Some(x), Some(y)) => {
                s.push_str(&format!("{pad}{} [{}] {}\n", x.title(), r.change, r.note));
                s.push_str(&format!(
                    "{pad}    A{}\n{pad}    B{}\n",
                    figures(x),
                    figures(y)
                ));
            }
            (Some(x), None) => {
                s.push_str(&format!("{pad}{} [only in A]{}\n", x.title(), figures(x)))
            }
            (None, Some(y)) => {
                s.push_str(&format!("{pad}{} [only in B]{}\n", y.title(), figures(y)))
            }
            _ => {}
        }
    }
    let warn = |p: &Plan, name: &str, s: &mut String| {
        for n in p.flat() {
            for w in &n.warnings {
                s.push_str(&format!(
                    "{name}: [{}] {}: {}\n",
                    sev_word(w.severity),
                    n.title(),
                    w.text
                ));
            }
        }
    };
    s.push('\n');
    warn(a, "A", &mut s);
    warn(b, "B", &mut s);
    s
}

pub fn show(app: &mut App, a: Plan, b: Plan) {
    let diff = compare(&a, &b);
    let f = ui::form(app, "Compare Query Plans", 1320, 780);
    let top = ui::panel(app, f, f, Align::Top, 36);
    let bottom = ui::panel(app, f, f, Align::Bottom, 190);
    let text = diff_text(&a, &b, &diff);
    ui::memo(app, f, bottom, Align::Client, &text);

    let mut va = PlanGraph::new(a.clone());
    let mut vb = PlanGraph::new(b.clone());
    let mut to_b: HashMap<usize, usize> = HashMap::new();
    let mut to_a: HashMap<usize, usize> = HashMap::new();
    for r in &diff.rows {
        if let (Some(x), Some(y)) = (r.a, r.b) {
            to_b.insert(x, y);
            to_a.insert(y, x);
        }
        if let Some(c) = change_rgb(r.change) {
            if let Some(x) = r.a {
                va.marks.insert(x, c);
            }
            if let Some(y) = r.b {
                vb.marks.insert(y, c);
            }
        }
    }
    let va = Rc::new(RefCell::new(va));
    let vb = Rc::new(RefCell::new(vb));
    let ids: Rc<RefCell<(ComponentId, ComponentId)>> = Rc::new(RefCell::new((f, f)));
    let pick = |mine: Rc<RefCell<PlanGraph>>,
                other: Rc<RefCell<PlanGraph>>,
                map: HashMap<usize, usize>,
                ids: Rc<RefCell<(ComponentId, ComponentId)>>,
                first: bool|
     -> Picked {
        Rc::new(move |app, id| {
            mine.borrow_mut().selected = id;
            other.borrow_mut().selected = id.and_then(|i| map.get(&i).copied());
            // Both graphs show the pair.
            let (x, y) = *ids.borrow();
            let (mine_id, other_id) = if first { (x, y) } else { (y, x) };
            for (c, v) in [(mine_id, &mine), (other_id, &other)] {
                let sel: Vec<usize> = v.borrow().selected.into_iter().collect();
                app.with_taken_as::<GraphView, _>(c, |_app, g| g.set_selected(&sel));
            }
        })
    };
    let left = graph_pane(
        app,
        f,
        f,
        Align::Left,
        650,
        va.clone(),
        pick(va.clone(), vb.clone(), to_b, ids.clone(), true),
    );
    let right = graph_pane(
        app,
        f,
        f,
        Align::Client,
        0,
        vb.clone(),
        pick(vb.clone(), va.clone(), to_a, ids.clone(), false),
    );
    *ids.borrow_mut() = (left, right);

    let bar = iconbar::icon_bar(
        app,
        f,
        top,
        "DbPlanCmp",
        vec![
            tool("fit", "scan", "Fit", "", "Fit both plans into their halves"),
            tool(
                "zoom_in",
                "zoom-in",
                "Zoom in",
                "",
                "Make both graphs bigger",
            ),
            tool(
                "zoom_out",
                "zoom-out",
                "Zoom out",
                "",
                "Make both graphs smaller",
            ),
            SEP,
            tool(
                "copy",
                "copy",
                "Copy the comparison",
                "",
                "Copy the comparison as text",
            ),
        ],
    );
    bar.place(app, Rect::bounds(4, 3, bar.width, 30));
    {
        let ids1 = ids.clone();
        bar.on(app, "fit", move |app| {
            let (l, r) = *ids1.borrow();
            fit(app, l);
            fit(app, r);
        });
        for (name, k) in [("zoom_in", 1.25f64), ("zoom_out", 0.8f64)] {
            let ids = ids.clone();
            bar.on(app, name, move |app| {
                let (l, r) = *ids.borrow();
                zoom(app, l, k);
                zoom(app, r, k);
            });
        }
        let text = text.clone();
        bar.on(app, "copy", move |app| app.set_clipboard_text(&text));
    }
    app.sync();
    fit(app, left);
    fit(app, right);
    app.show_modal(f);
    app.destroy(f);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::plan_parse::parse_pg_json;

    #[test]
    fn the_comparison_text_names_both_plans_and_the_differences() {
        let a = parse_pg_json(include_str!(
            "../../../../../tests/fixtures/plans/pg_seq.json"
        ))
        .unwrap();
        let b = parse_pg_json(include_str!(
            "../../../../../tests/fixtures/plans/pg_idx_analyze.json"
        ))
        .unwrap();
        let d = compare(&a, &b);
        let t = diff_text(&a, &b, &d);
        assert!(t.contains("Plan A") && t.contains("Plan B"));
        assert!(
            t.contains("[only in A]") && t.contains("[only in B]"),
            "{t}"
        );
        assert!(
            t.contains("A: [warning]") || t.contains("A: [problem]"),
            "{t}"
        );
        assert!(change_rgb("same").is_none() && change_rgb("faster").is_some());
    }
}
