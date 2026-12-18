use super::snapshot_data::{Context, Snapshot};
use super::*;

#[derive(Default)]
pub(super) struct State {
    saved: Option<Snapshot>,
    comparison: Option<Table>,
    page: usize,
    notice: Option<String>,
    buttons: Option<[Handle<Button>; 3]>,
}

impl DebugFeature {
    fn snapshot_ready(&self) -> bool {
        self.phase == Phase::Paused
            && self.visual.epoch == self.epoch
            && self.visual.pending == 0
            && self.visual.error.is_none()
            && self.visual.source.is_some()
            && self.selected_frame().is_some()
    }

    fn current_snapshot(&self) -> Result<Snapshot, String> {
        if !self.snapshot_ready() {
            return Err(
                "Pause and finish loading a valid table page before capturing or comparing.".into(),
            );
        }
        let source = self.visual.source.as_ref().ok_or("Load a source first.")?;
        let frame = self
            .selected_frame()
            .ok_or("Select a paused frame first.")?;
        let context = Context {
            source: self
                .visual
                .source_expression
                .clone()
                .unwrap_or_else(|| source.name.clone()),
            expression: self.visual.source_expression.is_some(),
            start: self.visual.start,
            count: self.visual.count,
            thread: self.thread_id,
            frame: frame.name.clone(),
            path: frame
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            depth: self.frame_index,
            line: frame.line,
            epoch: self.epoch,
        };
        Snapshot::capture(
            context,
            &self.visual.vars,
            &self.visual.fields,
            &self.visual.table.columns,
        )
    }

    pub(super) fn capture_visual_snapshot(&mut self, ide: &mut Ide, app: &mut App) {
        self.visual.snapshot.notice = Some(match self.current_snapshot() {
            Ok(snapshot) => {
                let message = format!(
                    "Snapshot captured: {} at line {}. Step, reload the same source/page, then Compare.",
                    snapshot.context.source, snapshot.context.line
                );
                self.visual.snapshot.saved = Some(snapshot);
                self.visual.snapshot.comparison = None;
                if let Some(c) = self.visual.controls {
                    app[c.mode].set_item_index(0);
                }
                message
            }
            Err(message) => message,
        });
        self.render_visual(ide, app);
    }

    pub(super) fn compare_visual_snapshot(&mut self, ide: &mut Ide, app: &mut App) {
        let result = self.current_snapshot().and_then(|current| {
            let saved = self
                .visual
                .snapshot
                .saved
                .as_ref()
                .ok_or("Capture a snapshot first.")?;
            let table = saved.compare(&current)?;
            Ok((
                table,
                format!(
                    "{} | {} | thread {:?} | captured line {} → current line {}",
                    saved.context.source,
                    saved.context.frame,
                    saved.context.thread,
                    saved.context.line,
                    current.context.line
                ),
            ))
        });
        match result {
            Ok((table, notice)) => {
                self.visual.snapshot.comparison = Some(table);
                self.visual.snapshot.page = 0;
                self.visual.snapshot.notice = Some(notice);
                if let Some(c) = self.visual.controls {
                    app[c.mode].set_item_index(4);
                }
            }
            Err(message) => {
                self.visual.snapshot.comparison = None;
                self.visual.snapshot.notice = Some(message);
            }
        }
        self.render_visual(ide, app);
    }

    pub(in super::super) fn reset_visual_snapshot(&mut self, app: &mut App) {
        let buttons = self.visual.snapshot.buttons;
        self.visual.snapshot = State {
            buttons,
            ..State::default()
        };
        if let Some(c) = self.visual.controls
            && app[c.mode].item_index() == 4
        {
            app[c.mode].set_item_index(0);
        }
        self.update_snapshot_buttons(app);
    }

    pub(super) fn invalidate_comparison(&mut self, app: &mut App) {
        let had_comparison = self.visual.snapshot.comparison.is_some();
        self.visual.snapshot.comparison = None;
        // Keep the reset notice across the consecutive invalidations of one reload.
        const RESET: &str = "Comparison was reset by the reload; Compare again to refresh it.";
        if had_comparison {
            self.visual.snapshot.notice = Some(RESET.into());
        } else if self.visual.snapshot.notice.as_deref() != Some(RESET) {
            self.visual.snapshot.notice = None;
        }
        self.visual.snapshot.page = 0;
        if let Some(c) = self.visual.controls
            && app[c.mode].item_index() == 4
        {
            app[c.mode].set_item_index(0);
        }
    }

    pub(super) fn install_snapshot_buttons(&mut self, buttons: [Handle<Button>; 3]) {
        self.visual.snapshot.buttons = Some(buttons);
    }

    pub(super) fn update_snapshot_buttons(&self, app: &mut App) {
        if let Some([capture, compare, clear]) = self.visual.snapshot.buttons {
            app[capture].ctl.set_enabled(self.snapshot_ready());
            app[compare]
                .ctl
                .set_enabled(self.snapshot_ready() && self.visual.snapshot.saved.is_some());
            app[clear]
                .ctl
                .set_enabled(self.visual.snapshot.saved.is_some());
        }
    }

    /// Leaves Comparison mode again when there is nothing to show, so that
    /// selecting it never reloads or invalidates anything. Returns true when reverted.
    pub(super) fn reject_empty_comparison(&mut self, app: &mut App) -> bool {
        let Some(c) = self.visual.controls else {
            return false;
        };
        if app[c.mode].item_index() != 4 || self.visual.snapshot.comparison.is_some() {
            return false;
        }
        app[c.mode].set_item_index(0);
        self.visual.snapshot.notice =
            Some("No comparison yet. Capture a snapshot, then Compare.".into());
        true
    }

    pub(super) fn snapshot_message(&self, text: String) -> String {
        // Errors and in-flight loads always win over snapshot notices.
        if self.visual.error.is_some() || self.visual.pending > 0 {
            return text;
        }
        if let Some(notice) = &self.visual.snapshot.notice {
            return format!("{text} | {notice}");
        }
        if self.visual.snapshot.saved.is_some() {
            format!("{text} | Snapshot saved")
        } else {
            text
        }
    }

    pub(super) fn render_comparison(&self, app: &mut App) {
        let Some(c) = self.visual.controls else {
            return;
        };
        let state = &self.visual.snapshot;
        app[c.grid].set_col_count(5);
        let rows = state
            .comparison
            .as_ref()
            .map(|t| t.rows.as_slice())
            .unwrap_or_default();
        let start = state.page.min(rows.len());
        let end = (start + PAGE_SIZE as usize).min(rows.len());
        app[c.grid].set_row_count(end - start + 1);
        for (column, name) in ["Name", "Field", "Status", "Before", "Current"]
            .iter()
            .enumerate()
        {
            app[c.grid].set_cell(column, 0, *name);
            app[c.grid].set_col_width(column, if column < 3 { 105 } else { 180 });
        }
        for (index, row) in rows[start..end].iter().enumerate() {
            for (column, value) in row.iter().enumerate() {
                app[c.grid].set_cell(column, index + 1, value);
            }
        }
        let message = format!(
            "{} | comparison {}-{} of {} cells; Previous/Next pages, Copy CSV exports all",
            self.visual
                .error
                .as_deref()
                .or(state.notice.as_deref())
                .unwrap_or("Capture and Compare a loaded table page first."),
            if rows.is_empty() { 0 } else { start + 1 },
            end,
            rows.len()
        );
        app[c.info].set_caption(&message);
        app[c.info].ctl.set_hint(message);
    }

    pub(super) fn page_comparison(&mut self, ide: &mut Ide, app: &mut App, next: bool) -> bool {
        if !self
            .visual
            .controls
            .is_some_and(|c| app[c.mode].item_index() == 4)
        {
            return false;
        }
        let state = &mut self.visual.snapshot;
        let count = state.comparison.as_ref().map_or(0, |t| t.rows.len());
        state.page = if next && state.page + (PAGE_SIZE as usize) < count {
            state.page + PAGE_SIZE as usize
        } else if !next {
            state.page.saturating_sub(PAGE_SIZE as usize)
        } else {
            state.page
        };
        self.render_visual(ide, app);
        true
    }

    pub(super) fn copy_visual_csv(&self, app: &mut App) {
        let comparison = self
            .visual
            .controls
            .is_some_and(|c| app[c.mode].item_index() == 4);
        let refusal = if self.visual.pending != 0 {
            Some("Copy CSV is unavailable while data is still loading.")
        } else if comparison && self.visual.snapshot.comparison.is_none() {
            Some("There is no comparison to copy. Capture a snapshot, then Compare.")
        } else {
            None
        };
        if let Some(message) = refusal {
            if let Some(c) = self.visual.controls {
                app[c.info].set_caption(message);
                app[c.info].ctl.set_hint(message);
            }
            return;
        }
        let table = if comparison {
            self.visual.snapshot.comparison.as_ref()
        } else {
            Some(&self.visual.table)
        };
        if let Some(table) = table {
            app.set_clipboard_text(&data::csv(table));
        }
    }
}

#[cfg(test)]
mod tests;
