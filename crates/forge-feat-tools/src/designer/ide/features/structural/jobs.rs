use super::*;
use crate::refactor::textpos::LineIndex;

use super::compute::{Computed, compute};

impl StructuralFeature {
    pub(super) fn start(&mut self, ide: &mut Ide, app: &mut App, replace: bool) {
        self.invalidate(app);
        let query = self
            .query
            .map(|q| app[q].text().to_string())
            .unwrap_or_default();
        let snapshot = match Snapshot::capture(ide, app, query) {
            Ok(s) => s,
            Err(error) => return self.message(ide, app, &error.to_string()),
        };
        if replace && app[snapshot.editor].read_only() {
            return self.message(
                ide,
                app,
                "The current file is read-only. Search is available; replacement is disabled.",
            );
        }
        let replacement = replace.then(|| {
            self.replacement
                .map(|r| app[r].text().to_string())
                .unwrap_or_default()
        });
        let worker_replacement = replacement.clone();
        let generation = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_snapshot = snapshot.clone();
        let (sender, me) = (app.sender(), ide.component_id());
        let flag = Arc::clone(&cancel);
        let task =
            crate::designer::ide::features::bgtasks::register("Structural search", move || {
                flag.store(true, Ordering::Relaxed)
            });
        self.running = Some(Run {
            snapshot,
            cancel,
            replacement,
            _task: task,
        });
        self.message(ide, app, "Searching current file syntax...");
        let spawned = std::thread::Builder::new()
            .name("structural-search".into())
            .spawn(move || {
                let result = compute(
                    &worker_snapshot,
                    worker_replacement.as_deref(),
                    &worker_cancel,
                );
                sender.queue(move |app| {
                    with_feature::<StructuralFeature, _>(app, me, |f, ide, app| {
                        f.finished(ide, app, generation, result)
                    });
                });
            });
        if let Err(error) = spawned {
            self.invalidate(app);
            self.message(
                ide,
                app,
                &format!("Could not start structural search: {error}"),
            );
        }
    }

    fn finished(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        generation: u64,
        result: Result<Computed, engine::Error>,
    ) {
        if generation != self.generation {
            return;
        }
        let Some(run) = self.running.take() else {
            return;
        };
        if !run.snapshot.valid(ide, app)
            || self
                .query
                .is_some_and(|q| app[q].text() != run.snapshot.query)
            || run
                .replacement
                .as_ref()
                .is_some_and(|text| self.replacement.is_none_or(|r| app[r].text() != text))
        {
            return self.message(ide, app, "Search discarded because the source, editor, project or query changed. Search again.");
        }
        let computed = match result {
            Ok(result) => result,
            Err(error) => return self.message(ide, app, &error.to_string()),
        };
        if let Some(list) = self.list {
            app[list].items_mut().set_from_vec(computed.rows);
        }
        let count = computed.found.hits.len();
        let message = if computed.found.limited {
            format!(
                "Showing {count} matches; results truncated. Narrow the query before replacing."
            )
        } else {
            format!(
                "{count} match(es) in the current unsaved file. Double-click a result to select its source."
            )
        };
        let skip_note = if computed.skipped > 0 {
            format!(
                " Skipped {} nested or duplicate match(es); the outermost matches are replaced.",
                computed.skipped
            )
        } else {
            String::new()
        };
        self.message(ide, app, &format!("{message}{skip_note}"));
        if let Some(edits) = computed.edits.filter(|edits| !edits.is_empty()) {
            let request = super::refactor_ui::CheckedPlan {
                plan: crate::refactor::plan::Plan::edit(
                    "Structural Replace",
                    &run.snapshot.path,
                    edits,
                ),
                editor: run.snapshot.editor,
                version: run.snapshot.version,
                source: run.snapshot.source.to_string(),
            };
            let opened = ide
                .with_feature::<super::refactor_ui::RefactorFeature, _>(app, |f, ide, app| {
                    f.preview_checked_plan(ide, app, request)
                });
            match opened {
                None => self.message(
                    ide,
                    app,
                    "Refactor Preview is unavailable. No source was changed.",
                ),
                Some(false) => {
                    // The preview refused the plan; its own status names the cause
                    // (pending preview, read-only or changed source, split tab ...).
                    let cause = ide.last_message.trim().to_string();
                    let message = if cause.is_empty() {
                        "Refactor Preview refused the replacement. No source was changed."
                            .to_string()
                    } else {
                        format!("Replacement preview refused: {cause} No source was changed.")
                    };
                    self.message(ide, app, &message);
                }
                Some(true) => {
                    if let Some(note) = self.note {
                        app[note].set_caption(format!("{}{skip_note}", ide.last_message));
                    }
                }
            }
        }
        self.result = Some((run.snapshot, computed.found));
    }

    pub(super) fn select_result(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((snapshot, found)) = &self.result else {
            return;
        };
        if !snapshot.valid(ide, app) {
            self.invalidate(app);
            return;
        }
        let Some(hit) = self
            .list
            .and_then(|l| usize::try_from(app[l].item_index()).ok())
            .and_then(|i| found.hits.get(i))
        else {
            return;
        };
        let index = LineIndex::new(&snapshot.source);
        let (line, col) = index.char_pos(&snapshot.source, hit.range.start);
        let (end_line, end_col) = index.char_pos(&snapshot.source, hit.range.end);
        let position = |line, col| {
            Some(ccl::extra::TextPos::new(
                usize::try_from(line).ok()?,
                usize::try_from(col).ok()?,
            ))
        };
        if let (Some(start), Some(end)) = (position(line, col), position(end_line, end_col)) {
            app[snapshot.editor].select(start, end);
            app.set_focus(snapshot.editor.id());
            ide.update_code_status(app);
        }
    }
}
