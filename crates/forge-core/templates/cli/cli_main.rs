//! $NAME: a to-do list on the command line.  The subcommands are the
//! `Command` enum (clap); the settings come from $NAME.toml (serde + toml).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

/// A to-do list kept in a TOML file.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// The settings file (optional).
    #[arg(long, global = true, default_value = "$NAME.toml")]
    config: PathBuf,
    /// The task file, instead of the one the settings name.
    #[arg(long, global = true)]
    file: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Adds a task.
    Add {
        /// What to do.
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Lists the tasks (the default).
    List {
        /// The done ones too.
        #[arg(short, long)]
        all: bool,
    },
    /// Marks task N (as `list` numbers it) done.
    Done { n: usize },
    /// Removes the done tasks.
    Clean,
    /// Shows the settings in use.
    Config,
}

/// The settings file; every field may be left out.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// Where the tasks are kept.
    file: PathBuf,
    /// Whether `list` shows the done tasks without --all.
    show_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { file: PathBuf::from("tasks.toml"), show_done: false }
    }
}

impl Settings {
    fn load(path: &Path) -> Result<Settings> {
        if !path.exists() {
            return Ok(Settings::default());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("in {}", path.display()))
    }
}

/// The task file: `[[task]]` tables.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Tasks {
    #[serde(default, rename = "task")]
    items: Vec<Task>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Task {
    text: String,
    #[serde(default)]
    done: bool,
}

impl Tasks {
    fn load(path: &Path) -> Result<Tasks> {
        if !path.exists() {
            return Ok(Tasks::default());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("in {}", path.display()))
    }

    fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, toml::to_string_pretty(self)?).with_context(|| format!("writing {}", path.display()))
    }

    /// The list as `list` prints it, numbered from 1.
    fn render(&self, all: bool) -> String {
        let mut out = String::new();
        for (i, task) in self.items.iter().enumerate() {
            if all || !task.done {
                out.push_str(&format!("{:>3}. [{}] {}\n", i + 1, if task.done { 'x' } else { ' ' }, task.text));
            }
        }
        if out.is_empty() {
            out.push_str("Nothing to do.\n");
        }
        out
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings::load(&cli.config)?;
    let file = cli.file.clone().unwrap_or_else(|| settings.file.clone());
    let mut tasks = Tasks::load(&file)?;
    match cli.command.unwrap_or(Command::List { all: false }) {
        Command::Add { words } => {
            tasks.items.push(Task { text: words.join(" "), done: false });
            tasks.save(&file)?;
            println!("Added task {}.", tasks.items.len());
        }
        Command::List { all } => print!("{}", tasks.render(all || settings.show_done)),
        Command::Done { n } => {
            let Some(task) = n.checked_sub(1).and_then(|i| tasks.items.get_mut(i)) else {
                bail!("there is no task {n}");
            };
            task.done = true;
            let text = task.text.clone();
            tasks.save(&file)?;
            println!("Done: {text}");
        }
        Command::Clean => {
            let before = tasks.items.len();
            tasks.items.retain(|t| !t.done);
            tasks.save(&file)?;
            println!("Removed {} done task(s).", before - tasks.items.len());
        }
        Command::Config => {
            let state = if cli.config.exists() { "read" } else { "not found, so the defaults" };
            println!("{} ({state}):", cli.config.display());
            print!("{}", toml::to_string_pretty(&settings)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fill_in_defaults() {
        let s: Settings = toml::from_str("show_done = true").unwrap();
        assert!(s.show_done);
        assert_eq!(s.file, PathBuf::from("tasks.toml"));
    }

    #[test]
    fn tasks_round_trip_through_toml() {
        let tasks = Tasks { items: vec![Task { text: "a".into(), done: true }, Task { text: "b".into(), done: false }] };
        let text = toml::to_string_pretty(&tasks).unwrap();
        assert!(text.contains("[[task]]"), "{text}");
        assert_eq!(toml::from_str::<Tasks>(&text).unwrap(), tasks);
    }

    #[test]
    fn render_hides_done_tasks() {
        let tasks = Tasks { items: vec![Task { text: "old".into(), done: true }, Task { text: "new".into(), done: false }] };
        assert_eq!(tasks.render(false), "  2. [ ] new\n");
        assert_eq!(tasks.render(true), "  1. [x] old\n  2. [ ] new\n");
        assert_eq!(Tasks::default().render(true), "Nothing to do.\n");
    }
}
