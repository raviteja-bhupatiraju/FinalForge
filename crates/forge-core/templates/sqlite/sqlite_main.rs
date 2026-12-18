//! $NAME: notes kept in an SQLite database (src/db.rs has the SQL).

mod db;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

/// Notes in an SQLite database.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// The database file (made when missing).
    #[arg(long, default_value = "notes.db")]
    db: std::path::PathBuf,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Adds a note.
    Add {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Lists the notes, pinned first (the default).
    List,
    /// The notes that contain TEXT.
    Search { text: String },
    /// Pins note ID to the top (--off unpins it).
    Pin {
        id: i64,
        #[arg(long)]
        off: bool,
    },
    /// Deletes note ID.
    Delete { id: i64 },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let notes = db::Notes::open(&cli.db)?;
    match cli.command.unwrap_or(Command::List) {
        Command::Add { words } => println!("Added note {}.", notes.add(&words.join(" "))?),
        Command::List => print(&notes.list()?),
        Command::Search { text } => print(&notes.search(&text)?),
        Command::Pin { id, off } => {
            if !notes.pin(id, !off)? {
                bail!("there is no note {id}");
            }
        }
        Command::Delete { id } => {
            if !notes.delete(id)? {
                bail!("there is no note {id}");
            }
            println!("Deleted note {id}.");
        }
    }
    Ok(())
}

fn print(notes: &[db::Note]) {
    if notes.is_empty() {
        println!("No notes.");
    }
    for n in notes {
        println!("{:>4} {} {}  {}", n.id, if n.pinned { '*' } else { ' ' }, n.created, n.text);
    }
}
