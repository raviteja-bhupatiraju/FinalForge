//! The Getting Started checklist: a few first steps, each ticked by doing
//! it (opening a project, taking the tour, running a program), kept in the
//! settings.

use std::collections::BTreeSet;

/// What clicking an item does (the IDE maps it to a command).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewProject,
    OpenProject,
    /// A feature command by id (`Onboarding.ProductTour`).
    Ext(&'static str),
    /// Tools > Options at a page.
    Options(&'static str),
    /// File > Run.
    Run,
}

/// One step.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub key: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub action: Action,
}

/// The ids of the commands the checklist runs (the feature that owns them
/// is `features/onboarding.rs`; the others are other features').
pub mod cmd {
    pub const PRODUCT_TOUR: &str = "Onboarding.ProductTour";
    pub const CHECK_ENVIRONMENT: &str = "Onboarding.CheckEnvironment";
    pub const CHECKLIST: &str = "Onboarding.Checklist";
    pub const SAMPLE_DB_TOUR: &str = "Onboarding.SampleDatabaseTour";
    pub const TOUR_NEXT: &str = "Onboarding.TourNext";
    pub const TOUR_BACK: &str = "Onboarding.TourBack";
    pub const TOUR_STOP: &str = "Onboarding.TourStop";
    pub const PRINT_KEYS: &str = "Onboarding.PrintShortcuts";
}

pub const ITEMS: &[Item] = &[
    Item {
        key: "project",
        title: "Create or open a project",
        about: "a template, a sample, or a folder you already have",
        action: Action::NewProject,
    },
    Item {
        key: "tour",
        title: "Take the product tour",
        about: "the toolbar, docks, designer, Database Explorer and Run / Stop in a minute",
        action: Action::Ext(cmd::PRODUCT_TOUR),
    },
    Item {
        key: "environment",
        title: "Check your environment",
        about: "which compilers and tools are installed, and fixes for the missing ones",
        action: Action::Ext(cmd::CHECK_ENVIRONMENT),
    },
    Item {
        key: "toolchains",
        title: "Set up your toolchains",
        about: "install the build tools and language servers for Rust, Nim, Zig, Python and Craw",
        action: Action::Ext("Setup.Languages"),
    },
    Item {
        key: "lesson",
        title: "Open a sample or a language tour",
        about: "lessons for Rust, Nim, Zig and Craw that you run and check",
        action: Action::Ext("Tour.Open"),
    },
    Item {
        key: "keys",
        title: "Choose your keyboard layout",
        about: "Delphi, Eclipse, IntelliJ, Visual Studio or VS Code keys",
        action: Action::Options("Key Mappings"),
    },
    Item {
        key: "run",
        title: "Build and run a program",
        about: "Run builds the project and starts it",
        action: Action::Run,
    },
    Item {
        key: "database",
        title: "Explore the sample database",
        about: "Harbor Foods in the Database Explorer, a query, a diagram",
        action: Action::Ext(cmd::SAMPLE_DB_TOUR),
    },
    Item {
        key: "help",
        title: "Press F1 for help",
        about: "F1 opens the help of whatever has the focus",
        action: Action::Ext("Help.Context"),
    },
];

/// What is ticked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    done: BTreeSet<String>,
}

/// The settings key of the ticks (a comma list).
pub const SETTING: &str = "onboarding.done";

impl Progress {
    pub fn parse(s: &str) -> Progress {
        Progress {
            done: s
                .split(',')
                .map(str::trim)
                .filter(|k| ITEMS.iter().any(|i| i.key == *k))
                .map(str::to_string)
                .collect(),
        }
    }

    pub fn to_setting(&self) -> String {
        self.done.iter().cloned().collect::<Vec<_>>().join(",")
    }

    pub fn is_done(&self, key: &str) -> bool {
        self.done.contains(key)
    }

    /// Ticks `key`; whether it was new.
    pub fn mark(&mut self, key: &str) -> bool {
        ITEMS.iter().any(|i| i.key == key) && self.done.insert(key.to_string())
    }

    pub fn count(&self) -> usize {
        self.done.len()
    }

    pub fn complete(&self) -> bool {
        self.count() == ITEMS.len()
    }

    /// `3 of 8 done`.
    pub fn text(&self) -> String {
        format!("{} of {} done", self.count(), ITEMS.len())
    }

    /// The first step not done yet.
    pub fn next(&self) -> Option<&'static Item> {
        ITEMS.iter().find(|i| !self.is_done(i.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_survive_the_settings_and_unknown_keys_are_dropped() {
        let mut p = Progress::default();
        assert_eq!(p.text(), format!("0 of {} done", ITEMS.len()));
        assert!(p.mark("tour"));
        assert!(!p.mark("tour"), "twice is not new");
        assert!(!p.mark("nonsense"));
        p.mark("run");
        let back = Progress::parse(&format!("{},gone", p.to_setting()));
        assert_eq!(back, p);
        assert_eq!(back.next().unwrap().key, "project");
        assert!(!back.complete());
        let mut all = Progress::default();
        for i in ITEMS {
            all.mark(i.key);
        }
        assert!(all.complete() && all.next().is_none());
    }

    #[test]
    fn keys_are_unique() {
        for (i, a) in ITEMS.iter().enumerate() {
            assert!(ITEMS[i + 1..].iter().all(|b| b.key != a.key), "{}", a.key);
        }
    }
}
