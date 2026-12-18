use super::*;

impl DebugFeature {
    pub(super) fn reverse_or_restart(&mut self, ide: &mut Ide, app: &mut App, command: &str) {
        let frame = self
            .selected_frame()
            .filter(|f| f.can_restart != Some(false))
            .map(|f| f.id);
        let instruction = self.disasm_active(ide, app);
        let accepted = self
            .session
            .as_mut()
            .filter(|_| self.phase == Phase::Paused)
            .is_some_and(|s| match command {
                STEP_BACK => s.step_back(self.thread_id, instruction),
                REVERSE_CONTINUE => s.reverse_continue(self.thread_id),
                RESTART_FRAME => frame.is_some_and(|f| s.restart_frame(f)),
                _ => false,
            });
        if accepted {
            self.resumed(ide, app);
        } else {
            ide.set_status(
                app,
                "This operation needs a paused program and support from the debug adapter.",
            );
        }
    }

    pub(super) fn resumed(&mut self, ide: &mut Ide, app: &mut App) {
        self.phase = Phase::Running;
        self.clear_visual(
            app,
            "Program is running. Pause it and Refresh to load current values.",
        );
        self.discard_view_requests(ide, app);
        self.set_exec(ide, app, None);
        self.clear_inline(ide, app);
        self.disasm_running(ide, app);
        ide.set_status_item(app, "debug", "Debug: running");
        self.update_commands(ide, app);
    }

    pub(super) fn refresh_invalidated(&mut self, ide: &mut Ide, app: &mut App) {
        if self.phase != Phase::Paused {
            return;
        }
        self.discard_view_requests(ide, app);
        self.clear_inline(ide, app);
        self.select_frame(ide, app, self.frame_index);
        if let Some(s) = self.session.as_mut() {
            s.threads();
            if let Some(thread) = self.thread_id {
                s.stack(thread);
            }
        }
    }

    fn discard_view_requests(&mut self, ide: &mut Ide, app: &mut App) {
        self.epoch = self.epoch.wrapping_add(1);
        self.tags.retain(|_, tag| match tag {
            // Write replies are never discarded: the adapter may send `invalidated`
            // before the setVariable/writeMemory response, and the reply must still run.
            Tag::Console { .. }
            | Tag::Tool
            | Tag::DataInfo { .. }
            | Tag::SetValue { .. }
            | Tag::MemoryWrite { .. } => true,
            Tag::Visual { .. }
            | Tag::VisualEvaluate { .. }
            | Tag::Page { .. }
            | Tag::Scope { .. }
            | Tag::Watch { .. }
            | Tag::Hover { .. }
            | Tag::Goto { .. }
            | Tag::Disassembly { .. }
            | Tag::Memory
            | Tag::MemoryProbe { .. }
            | Tag::MemoryPointer { .. }
            | Tag::MemoryAddress { .. }
            | Tag::Revalued { .. }
            | Tag::Completions { .. } => false,
        });
        if let Some((path, _, _, _)) = self.hover_shown.take()
            && let Some(editor) = ide.editor_of(&path)
        {
            app[editor].hide_hover();
        }
    }
}
