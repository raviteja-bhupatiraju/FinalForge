use super::*;
use ccl::extra::TextPos;

mod navigation;
mod storage;
#[cfg(test)]
mod tests;

pub const TOGGLE: &str = "Bookmarks.Toggle";
pub const NEXT: &str = "Bookmarks.Next";
pub const PREVIOUS: &str = "Bookmarks.Previous";
pub const LIST: &str = "Bookmarks.List";
pub const REMOVE: &str = "Bookmarks.Remove";
pub const CLEAR: &str = "Bookmarks.Clear";
const LAYER: &str = "bookmarks";

#[derive(Default)]
pub struct BookmarksFeature {
    root: Option<PathBuf>,
    saved: Vec<Bookmark>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct Bookmark {
    path: PathBuf,
    line: usize,
}

impl IdeFeature for BookmarksFeature {
    fn id(&self) -> &'static str {
        "bookmarks"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        [
            (TOGGLE, "Toggle &Bookmark", "Ctrl+Alt+F2"),
            (NEXT, "&Next Bookmark", "Alt+F2"),
            (PREVIOUS, "&Previous Bookmark", "Shift+Alt+F2"),
            (LIST, "&Bookmarks...", "Ctrl+Shift+F2"),
            (REMOVE, "&Remove Bookmark...", ""),
            (CLEAR, "&Clear All Bookmarks", ""),
        ]
        .into_iter()
        .map(|(id, label, key)| {
            let spec = CommandSpec::new(id, label)
                .menu("&Search/More Search Tools/&Bookmarks")
                .group(5);
            if key.is_empty() { spec } else { spec.key(key) }
        })
        .collect()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            TOGGLE => {
                let Some((path, pos)) = ide.current_location(app) else {
                    ide.set_status(app, "Open a code file to bookmark a line.");
                    return;
                };
                if self
                    .root
                    .as_ref()
                    .is_some_and(|root| !crate::debug::adapters::is_inside(&path, root))
                {
                    ide.set_status(
                        app,
                        "Activate this file's project before adding a bookmark.",
                    );
                    return;
                }
                let mut marks = ide.decorations_of(app, &path, LAYER).unwrap_or_default();
                let marked = marks.gutter.iter().any(|m| m.line == pos.line);
                marks.gutter.retain(|m| m.line != pos.line);
                if !marked {
                    marks.gutter.push(mark(pos.line));
                }
                ide.set_decorations(app, &path, LAYER, marks);
                ide.set_status(
                    app,
                    if marked {
                        "Bookmark removed."
                    } else {
                        "Bookmark added."
                    },
                );
                self.save(ide, app);
            }
            NEXT | PREVIOUS => self.step(ide, app, cmd == NEXT),
            LIST | REMOVE => self.pick(ide, app, cmd == REMOVE),
            CLEAR => {
                ide.clear_decoration_layer(app, LAYER);
                ide.set_status(app, "All project bookmarks cleared.");
                self.save(ide, app);
            }
            _ => {}
        }
    }

    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, _: ProjectChange) {
        self.save(ide, app);
        ide.clear_decoration_layer(app, LAYER);
        self.root = None;
        self.saved.clear();
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } => {
                app[*editor].track_decoration_history(LAYER);
                if let Some(mut d) = ide.decorations_of(app, path, LAYER) {
                    for m in &mut d.gutter {
                        m.line = m.line.min(app[*editor].line_count().saturating_sub(1));
                    }
                    app[*editor].set_decorations(LAYER, d);
                }
            }
            IdeEvent::ProjectOpened(root) | IdeEvent::ActiveRootChanged(root) => {
                if self.root.is_some() {
                    self.save(ide, app);
                    ide.clear_decoration_layer(app, LAYER);
                }
                self.root = Some(root.to_path_buf());
                self.saved.clear();
                self.load(ide, app);
            }
            IdeEvent::FileSaved(_) | IdeEvent::FileClosed(_) | IdeEvent::Shutdown => {
                self.save(ide, app)
            }
            _ => {}
        }
    }
}

fn mark(line: usize) -> GutterMark {
    GutterMark::new(line, GutterGlyph::Char('♦'), Color::Rgb(35, 145, 220))
        .with_tooltip("Bookmark — Ctrl+Alt+F2 to remove")
}
