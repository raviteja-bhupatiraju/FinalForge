//! $NAME: watches a folder (the current one, or the argument) and reports
//! what changes in it as it happens, until Ctrl+C.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecursiveMode, Watcher};

fn main() -> notify::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let dir = std::fs::canonicalize(&dir)?;
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    // The watcher sends events into the channel from its own thread.
    let mut watcher = notify::recommended_watcher(tx)?;
    watcher.watch(&dir, RecursiveMode::Recursive)?;
    println!("Watching {} (Ctrl+C stops)...", dir.display());
    for result in rx {
        match result {
            Ok(event) => {
                for line in describe(&event, &dir) {
                    println!("{line}");
                }
            }
            Err(e) => eprintln!("watch error: {e}"),
        }
    }
    Ok(())
}

/// A line per path `event` touched; none for events not worth showing
/// (reads, metadata, and cargo's work under target/).
fn describe(event: &Event, root: &Path) -> Vec<String> {
    let what = match event.kind {
        EventKind::Create(_) => "created",
        EventKind::Modify(ModifyKind::Name(_)) => "renamed",
        EventKind::Modify(ModifyKind::Metadata(_)) => return Vec::new(),
        EventKind::Modify(_) => "changed",
        EventKind::Remove(_) => "removed",
        _ => return Vec::new(),
    };
    event
        .paths
        .iter()
        .map(|p| p.strip_prefix(root).unwrap_or(p))
        .filter(|p| !p.starts_with("target"))
        .map(|p| format!("{what:>8}  {}", p.display()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, RemoveKind};

    #[test]
    fn describes_paths_from_the_root() {
        let root = PathBuf::from("project");
        let event = Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("notes.txt"));
        assert_eq!(describe(&event, &root), vec![" created  notes.txt"]);
        let event = Event::new(EventKind::Remove(RemoveKind::Any)).add_path(root.join("old.txt"));
        assert_eq!(describe(&event, &root), vec![" removed  old.txt"]);
    }

    #[test]
    fn skips_reads_and_target() {
        let root = PathBuf::from("project");
        assert!(describe(&Event::new(EventKind::Access(AccessKind::Any)).add_path(root.join("a")), &root).is_empty());
        assert!(describe(&Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("target").join("x")), &root).is_empty());
    }
}
