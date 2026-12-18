//! The query plan visualizer: SQL > Explain runs `EXPLAIN` (or `EXPLAIN ANALYZE`) in the form the
//! engine gives most detail (PostgreSQL and MySQL as JSON, MySQL's tree for ANALYZE, SQLite's
//! query plan rows, DuckDB's operator boxes), reads it into the common plan model
//! ([`crate::sqltools::plan`]) and shows it as a graph of boxes colored by their share of the
//! time, with warnings for full scans and bad estimates and the index each suggests.  Plans are
//! saved as files and two plans compared side by side.

pub mod compare;
pub mod graph;
pub mod view;

use super::*;
use crate::designer::ide::features::datatools::common::file_name;
use crate::sqltools::plan::Plan;

pub const COMPARE: &str = "DbPlan.Compare";
pub const OPEN: &str = "DbPlan.OpenSaved";

/// Plans kept to compare the next one with.
const KEPT: usize = 20;

#[derive(Default)]
pub struct DbPlanFeature {
    pub recent: Vec<Plan>,
}

impl DbPlanFeature {
    /// A plan was shown: it stays for comparing.
    pub fn remember(&mut self, plan: Plan) {
        self.recent.push(plan);
        if self.recent.len() > KEPT {
            self.recent.remove(0);
        }
    }
}

fn ask_plan(app: &mut App, title: &str) -> Option<Plan> {
    let n = file_name(
        app,
        "",
        "Query plan (*.json)|*.json|All files (*.*)|*.*",
        "json",
        title,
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

impl IdeFeature for DbPlanFeature {
    fn id(&self) -> &'static str {
        "dbplan"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(OPEN, "SQL: Open a Saved Query Plan..."),
            CommandSpec::new(COMPARE, "SQL: Compare Two Query Plans..."),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        let me = ide.component_id();
        match id {
            OPEN => {
                let recent = self.recent.clone();
                app.defer_until_back(me, move |app| {
                    if let Some(p) = ask_plan(app, "Open a saved plan") {
                        view::show(app, p, recent);
                    }
                });
            }
            _ => {
                let recent = self.recent.clone();
                app.defer_until_back(me, move |app| {
                    let (a, b) = if recent.len() >= 2 {
                        let n = recent.len();
                        (Some(recent[n - 2].clone()), Some(recent[n - 1].clone()))
                    } else {
                        let a = ask_plan(app, "Open the first plan (A)");
                        let b = a
                            .as_ref()
                            .and_then(|_| ask_plan(app, "Open the second plan (B)"));
                        (a, b)
                    };
                    if let (Some(a), Some(b)) = (a, b) {
                        compare::show(app, a, b);
                    }
                });
            }
        }
    }
}
