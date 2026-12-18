//! Guided tours: a list of steps, each pointing at a part of the window
//! with a few words (and, in the sample database walkthrough, doing
//! something first).  The IDE shows one step at a time next to its target
//! with Back, Next and Stop buttons; a tour can be started again from the
//! Help menu.

/// The part of the window a step points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Menu,
    Toolbar,
    Palette,
    Structure,
    Inspector,
    /// The editor area (tabs of the designer and the code).
    Editor,
    /// The form on the designer's canvas.
    Designer,
    /// The bottom panel (Messages, Output, Problems and the tool tabs).
    Messages,
    StatusBar,
    /// The tool window or tab of a feature page (`dbexplorer`, `sql`).
    Page(&'static str),
    /// The tool bar button of a command.
    Run,
    Stop,
    /// Nothing in particular: the step is shown at the middle.
    None,
}

/// One step.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub title: &'static str,
    pub text: &'static str,
    pub target: Target,
    /// A feature command run when the step is shown (the sample
    /// database tour adds the connection first).
    pub run: Option<&'static str>,
}

const fn step(title: &'static str, text: &'static str, target: Target) -> Step {
    Step {
        title,
        text,
        target,
        run: None,
    }
}

/// A tour.
#[derive(Clone, Copy, Debug)]
pub struct Tour {
    pub id: &'static str,
    pub title: &'static str,
    pub steps: &'static [Step],
    /// The checklist item it ticks when it reaches its last step.
    pub ticks: &'static str,
}

pub static PRODUCT: Tour = Tour {
    id: "product",
    title: "Tour of Final Forge",
    ticks: "tour",
    steps: &[
        step(
            "The menus",
            "Every command is in a menu, with its key beside it. The command bar finds a file (Ctrl+P) or a command (Shift+Ctrl+P) by a few letters, and symbols, lines and text with a prefix (@ : %), so you rarely need to look for one.",
            Target::Menu,
        ),
        step(
            "The tool bar",
            "New, Open, Save, the designer's grid and snap, and Run and Stop. Hold the pointer over a button for its name, key and what it does.",
            Target::Toolbar,
        ),
        step(
            "The Tool Palette",
            "The components of CCL, in groups. Click one, then click the form to drop it, or drag it. The box above filters by name. F1 on a component opens its reference page.",
            Target::Palette,
        ),
        step(
            "The form designer",
            "The Design tab is the form as the running program shows it. Select a component to move or size it; right-click for its commands. Toggle Form/Unit switches between the form and its code.",
            Target::Designer,
        ),
        step(
            "The Structure tree",
            "The form's components as a tree, with their owners. Select one here when it is hidden behind another on the form.",
            Target::Structure,
        ),
        step(
            "The Object Inspector",
            "Properties on the first tab, events on the second. Change a property and the form changes at once; double-click an event to write its handler in the code. F1 on a row opens that property's help.",
            Target::Inspector,
        ),
        step(
            "The code editor",
            "Code files open as tabs beside the form's. Completion, diagnostics and go to definition come from the language server (rust-analyzer for Rust; Nim, Zig, Python and Craw have theirs).",
            Target::Editor,
        ),
        step(
            "The Database Explorer",
            "Connections to SQLite, PostgreSQL, MySQL and ODBC databases. Expand one for its tables and views, right-click a table for rows, a diagram or SQL. Database: Add Sample Database (Harbor Foods) makes one to try.",
            Target::Page("dbexplorer"),
        ),
        step(
            "Messages and tool tabs",
            "Build messages, the program's output, Problems, the SQL results, Test Explorer, Terminal and the debugger's pages live here. Click a message to go to its line.",
            Target::Messages,
        ),
        step(
            "Run",
            "Builds the project and starts it. In a language tour F9 runs the lesson you are reading.",
            Target::Run,
        ),
        step(
            "Stop",
            "Stops the build or the program, with everything it started.",
            Target::Stop,
        ),
        step(
            "Help is one key away",
            "F1 opens the help of what has the focus: a property, a component, a word in the code. Help > Search Help searches every page, Help > Keyboard Shortcuts lists your keys, and Help > Product Tour plays this tour again.",
            Target::StatusBar,
        ),
    ],
};

pub static HARBOR_FOODS: Tour = Tour {
    id: "harborfoods",
    title: "Sample database walkthrough",
    ticks: "database",
    steps: &[
        Step {
            title: "Add Harbor Foods",
            text: "Harbor Foods is a food wholesaler in 13 tables, with foreign keys, views, triggers and 250 orders. It is a SQLite file in your data folder, and its connection is now in the Database Explorer. Expand it.",
            target: Target::Page("dbexplorer"),
            run: Some("DemoDb.AddHarborFoods"),
        },
        step(
            "Browse the schema",
            "Tables list their columns with primary and foreign keys marked; views come with them. The filter box finds a table or a column. F4 shows a table's Properties, its References and its DDL.",
            Target::Page("dbexplorer"),
        ),
        step(
            "Draw the diagram",
            "Right-click Harbor Foods and choose Show Data Diagram: every table and the foreign keys between them. order_details has a two-column key and employees points at itself.",
            Target::Page("dbexplorer"),
        ),
        step(
            "Ask a question in SQL",
            "File > New SQL Script opens a script; Choose the Connection picks Harbor Foods. Write a query, press Run (Ctrl+Alt+Enter runs the statement at the caret) and read the result tab. Try: SELECT country, COUNT(*) FROM customers GROUP BY country;",
            Target::Page("sql"),
        ),
        step(
            "Ask it by drawing",
            "Tools > Database > Query Editor: drop orders and customers on the canvas (the join is drawn from the foreign key), tick columns, choose Group By and Sum in the grid. The SQL below is editable and reads back into the canvas.",
            Target::Menu,
        ),
        step(
            "Bind it to a form",
            "Right-click Harbor Foods > Create Data Module makes a connection, a table and a data source for each table. In a new application drag the customers table onto the form: a grid bound to it. Drag single columns for labeled, bound controls.",
            Target::Page("dbexplorer"),
        ),
    ],
};

pub static TOURS: &[&Tour] = &[&PRODUCT, &HARBOR_FOODS];

pub fn by_id(id: &str) -> Option<&'static Tour> {
    TOURS.iter().copied().find(|t| t.id == id)
}

/// A tour being shown.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub tour: &'static Tour,
    pub index: usize,
}

impl Run {
    pub fn start(tour: &'static Tour) -> Run {
        Run { tour, index: 0 }
    }

    pub fn step(&self) -> &'static Step {
        &self.tour.steps[self.index]
    }

    pub fn is_first(&self) -> bool {
        self.index == 0
    }

    pub fn is_last(&self) -> bool {
        self.index + 1 == self.tour.steps.len()
    }

    /// `Step 3 of 12`.
    pub fn counter(&self) -> String {
        format!("Step {} of {}", self.index + 1, self.tour.steps.len())
    }

    /// Goes forward; `false` at the last step (the tour is over).
    pub fn forward(&mut self) -> bool {
        if self.is_last() {
            return false;
        }
        self.index += 1;
        true
    }

    pub fn back(&mut self) -> bool {
        if self.is_first() {
            return false;
        }
        self.index -= 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_walks_the_steps_and_stops_at_the_ends() {
        let mut r = Run::start(&PRODUCT);
        assert!(r.is_first() && !r.back());
        assert_eq!(r.counter(), format!("Step 1 of {}", PRODUCT.steps.len()));
        while r.forward() {}
        assert!(r.is_last() && !r.forward());
        assert!(r.back());
    }

    #[test]
    fn the_tours_cover_what_the_brief_names_and_tick_real_checklist_items() {
        let targets: Vec<Target> = PRODUCT.steps.iter().map(|s| s.target).collect();
        for t in [
            Target::Toolbar,
            Target::Designer,
            Target::Page("dbexplorer"),
            Target::Run,
            Target::Stop,
            Target::Palette,
        ] {
            assert!(targets.contains(&t), "{t:?}");
        }
        for t in TOURS {
            assert!(
                crate::onboarding::checklist::ITEMS
                    .iter()
                    .any(|i| i.key == t.ticks),
                "{}",
                t.id
            );
            assert!(
                t.steps
                    .iter()
                    .all(|s| !s.title.is_empty() && !s.text.is_empty())
            );
            assert!(by_id(t.id).is_some());
        }
    }
}
