mod compute;
mod engine;
mod jobs;
mod snapshot;
mod template;
mod ui;

use super::*;
use ccl::stdctrls::Label;
use snapshot::Snapshot;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub const PAGE: &str = "structural";
pub const SHOW: &str = "Structural.Show";
pub const SEARCH: &str = "Structural.Search";
pub const PREVIEW: &str = "Structural.Preview";
pub const CANCEL: &str = "Structural.Cancel";
const RUST_QUERY: &str =
    "(call_expression function: (identifier) @name arguments: (arguments) @args) @match";

struct Run {
    snapshot: Snapshot,
    cancel: Arc<AtomicBool>,
    replacement: Option<String>,
    /// FEATB-16: on the Background Tasks list until the run is dropped.
    _task: crate::designer::ide::features::bgtasks::TaskGuard,
}

#[derive(Default)]
pub struct StructuralFeature {
    query: Option<Handle<Edit>>,
    replacement: Option<Handle<Edit>>,
    list: Option<Handle<ListBox>>,
    note: Option<Handle<Label>>,
    running: Option<Run>,
    result: Option<(Snapshot, engine::Found)>,
    generation: u64,
}

impl Drop for StructuralFeature {
    fn drop(&mut self) {
        if let Some(run) = &self.running {
            run.cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl IdeFeature for StructuralFeature {
    fn id(&self) -> &'static str {
        "structural"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "Structural Search and Replace...")
                .menu("&Search/More Search Tools")
                .group(6),
            CommandSpec::new(SEARCH, "Structural Search: Find Matches"),
            CommandSpec::new(PREVIEW, "Structural Search: Preview Replacement"),
            CommandSpec::new(CANCEL, "Structural Search: Cancel"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Structural Search",
            place: PagePlace::Bottom,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                if let Some(query) = self.query {
                    app.set_focus(query.id());
                }
            }
            SEARCH | PREVIEW => {
                ide.show_page(app, PAGE);
                self.start(ide, app, cmd == PREVIEW);
            }
            CANCEL => {
                self.invalidate(app);
                self.message(
                    ide,
                    app,
                    "Structural search canceled. No source was changed.",
                );
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let snapshot = self
            .running
            .as_ref()
            .map(|run| &run.snapshot)
            .or_else(|| self.result.as_ref().map(|(snapshot, _)| snapshot));
        if snapshot.is_some_and(|s| {
            !s.valid(ide, app) || self.query.is_some_and(|q| app[q].text() != s.query)
        }) {
            self.invalidate(app);
            if let Some(note) = self.note {
                app[note].set_caption("Source, editor, project or query changed. Search again.");
            }
        }
    }

    fn project_closed(&mut self, _ide: &mut Ide, app: &mut App, _change: ProjectChange) {
        self.invalidate(app);
    }
}

impl StructuralFeature {
    /// A query or replacement field changed (its event arrives a round late, so a search started
    /// right after the edit already runs with the new text and must not be dropped).
    fn field_edited(&mut self, app: &mut App) {
        let current = self.running.as_ref().is_some_and(|run| {
            self.query
                .is_some_and(|q| app[q].text() == run.snapshot.query)
                && run
                    .replacement
                    .as_ref()
                    .is_none_or(|text| self.replacement.is_some_and(|r| app[r].text() == text))
        });
        if !current {
            self.invalidate(app);
        }
    }

    fn invalidate(&mut self, app: &mut App) {
        if let Some(run) = self.running.take() {
            run.cancel.store(true, Ordering::Relaxed);
        }
        self.generation = self.generation.wrapping_add(1);
        self.result = None;
        if let Some(list) = self.list {
            app[list].items_mut().set_from_vec(Vec::new());
        }
        if let Some(note) = self.note {
            app[note].set_caption("Search again to update results.");
        }
    }

    fn message(&self, ide: &mut Ide, app: &mut App, message: &str) {
        if let Some(note) = self.note {
            app[note].set_caption(message);
            app[note].ctl.set_hint(message);
            app[note].ctl.set_show_hint(true);
        }
        ide.set_status(app, message);
    }
}

#[cfg(test)]
mod tests;
