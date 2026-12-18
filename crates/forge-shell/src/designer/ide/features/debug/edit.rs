//! What the debugger changes while paused: inline values in the editor,
//! Set Next Statement, values edited in Locals and Watches, data
//! breakpoints (Break When Value Changes, kept by the project and armed
//! again by each session) and function breakpoints.

use super::*;
use crate::debug::breakpoints::FUNCTION_IDS;
use crate::debug::session::{DataBreakpoint, DataBreakpointInfo, GotoTarget};

impl DebugFeature {
    // ---- inline values -------------------------------------------------------------------

    /// Shows the selected frame's locals at the end of the lines of its
    /// function that name them (Debug > Show Inline Values).
    pub(super) fn show_inline(&mut self, ide: &mut Ide, app: &mut App) {
        self.clear_inline(ide, app);
        if !Self::inline_on(ide) || self.phase != Phase::Paused || self.inline_vars.is_empty() {
            return;
        }
        let Some((path, line, _)) = self.exec.clone() else {
            return;
        };
        let lines: Vec<String> = match ide.editor_of(&path) {
            Some(e) => (0..app[e].line_count())
                .map(|i| app[e].line_text(i))
                .collect(),
            None => std::fs::read_to_string(&path)
                .map(|t| t.lines().map(str::to_string).collect())
                .unwrap_or_default(),
        };
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let hints = crate::debug::views::inline_values(&refs, line, &self.inline_vars);
        if hints.is_empty() {
            return;
        }
        let mut d = Decorations::default();
        for (l, text) in hints {
            d.ghost.push(GhostText::new(l, format!("   {text}")));
        }
        ide.set_decorations(app, &path, INLINE_LAYER, d);
        self.inline_file = Some(path);
    }

    pub(super) fn clear_inline(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(p) = self.inline_file.take() {
            ide.set_decorations(app, &p, INLINE_LAYER, Decorations::default());
        }
    }

    /// The inline values shown in `path` (tests): `(line, text)`.
    pub fn inline_hints(&self, ide: &Ide, app: &App, path: &Path) -> Vec<(usize, String)> {
        ide.decorations_of(app, path, INLINE_LAYER)
            .map(|d| {
                d.ghost
                    .iter()
                    .map(|g| (g.line, g.text.trim().to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---- set next statement --------------------------------------------------------------

    /// Debug > Set Next Statement: the paused function goes on at the
    /// caret's line (the adapter's `gotoTargets` and `goto`).
    pub(super) fn set_next_statement(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((path, line)) = Self::caret_line(ide, app) else {
            ide.set_status(
                app,
                "Put the caret on the line to run next, then Set Next Statement.",
            );
            return;
        };
        self.move_next_statement(ide, app, &path, line);
    }

    /// Set Next Statement to `line` (0-based) of `path`: the caret's line,
    /// or where the execution arrow was dragged to in the gutter.
    pub fn move_next_statement(&mut self, ide: &mut Ide, app: &mut App, path: &Path, line: usize) {
        let keys = Self::keys(ide, SET_NEXT);
        let Some(s) = self
            .session
            .as_ref()
            .filter(|_| self.phase == Phase::Paused)
        else {
            ide.set_status(
                app,
                format!(
                    "Set Next Statement{keys} moves a paused program: stop at a breakpoint first."
                ),
            );
            return;
        };
        if !s.supports("supportsGotoTargetsRequest") {
            ide.set_status(
                app,
                format!(
                    "{} cannot move the next statement (no gotoTargets); CodeLLDB can.",
                    s.kind().name()
                ),
            );
            return;
        }
        let Some(frame) = self.frames.first().cloned() else {
            return;
        };
        if self.frame_index != 0 {
            ide.set_status(app, "Set Next Statement moves the top frame: double-click the first frame in Call Stack first.");
            return;
        }
        if !frame.path.as_ref().is_some_and(|p| {
            crate::lsp::same_path(p, path) || crate::lsp::same_path(&canonical(p), &canonical(path))
        }) {
            ide.set_status(app, "Set Next Statement stays in the paused function: put the caret on a line of the file with the yellow arrow.");
            return;
        }
        self.goto_line(path, line + 1);
    }

    /// Asks where line `line` (1-based) of `path` can run next.
    pub fn goto_line(&mut self, path: &Path, line: usize) {
        let tag = self.tag(Tag::Goto { line });
        let sent = self
            .path_alias
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.to_path_buf());
        if let Some(s) = self.session.as_mut() {
            s.goto_targets(&sent, line, tag);
        }
    }

    pub(super) fn goto_targets_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        result: Result<Vec<GotoTarget>, String>,
    ) {
        let Some(Tag::Goto { line }) = self.tags.remove(&tag) else {
            return;
        };
        match result {
            Ok(targets) if !targets.is_empty() => {
                let target = targets
                    .iter()
                    .find(|t| t.line == line)
                    .unwrap_or(&targets[0])
                    .clone();
                let t = self.thread_id;
                if let Some(s) = self.session.as_mut() {
                    s.goto(t, target.id);
                    self.goto_requested = true;
                }
                ide.set_status(
                    app,
                    format!(
                        "Next statement: {}.",
                        if target.label.is_empty() {
                            format!("line {line}")
                        } else {
                            target.label.clone()
                        }
                    ),
                );
            }
            Ok(_) => ide.set_status(
                app,
                format!("Line {line} has no code the program can go on at."),
            ),
            Err(e) => ide.set_status(app, format!("Set Next Statement: {e}")),
        }
    }

    // ---- editing values ------------------------------------------------------------------

    /// Whether `node` of `pane` is a value that can be edited.
    pub(super) fn can_edit(&self, pane: panes::Pane, node: NodeId) -> bool {
        if self.phase != Phase::Paused {
            return false;
        }
        match pane {
            panes::Pane::Locals => self
                .ui
                .local_vars
                .get(&node)
                .is_some_and(|v| !panes::not_available(&v.value)),
            panes::Pane::Watches => {
                self.ui.watch_vars.contains_key(&node) || self.ui.watch_nodes_contains(node)
            }
        }
    }

    /// Edit Value: starts editing the selected Locals row in place.
    pub(super) fn edit_selected_value(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.locals else { return };
        let Some(n) = app[t].selected() else {
            ide.set_status(
                app,
                "Select a variable in Locals first, then Edit Value (F2).",
            );
            return;
        };
        if !self.can_edit(panes::Pane::Locals, n) {
            ide.set_status(app, "Only a paused program's variables can be changed.");
            return;
        }
        app.with_taken_as::<TreeView, _>(t, |app, tv| tv.edit_node(app, n));
    }

    /// A row was edited to `text`: the adapter sets the value.
    pub fn value_edited(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        pane: panes::Pane,
        node: NodeId,
        old: &str,
        text: &str,
    ) {
        let Some(s) = self.session.as_ref() else {
            return;
        };
        let (kind, set_var, set_expr) = (
            s.kind(),
            s.supports("supportsSetVariable"),
            s.supports("supportsSetExpression"),
        );
        let frame = self.frame_id();
        let tree = match pane {
            panes::Pane::Locals => self.ui.locals,
            panes::Pane::Watches => self.ui.watches,
        };
        let restore = |app: &mut App| {
            if let Some(n) = tree.and_then(|t| app[t].items_mut().get_mut(node)) {
                n.text = old.to_string();
            }
        };
        let var = match pane {
            panes::Pane::Locals => self.ui.local_vars.get(&node).cloned(),
            panes::Pane::Watches => self
                .ui
                .watch_vars
                .get(&node)
                .filter(|_| self.ui.watch_index(node).is_none())
                .cloned(),
        };
        match var {
            Some(v) => {
                if !set_var {
                    restore(app);
                    ide.set_status(
                        app,
                        format!("{} cannot change values (no setVariable).", kind.name()),
                    );
                    return;
                }
                let value = panes::edited_value(text, v.type_name.as_deref());
                let container = self.container_of(app, pane, node);
                let tag = self.tag(Tag::SetValue {
                    pane,
                    node,
                    name: v.name.clone(),
                    type_name: v.type_name.clone(),
                    old: old.to_string(),
                });
                if let Some(s) = self.session.as_mut() {
                    s.set_variable(container, &v.name, &value, tag);
                }
            }
            None => {
                // A watch's own row: setExpression.
                let Some(index) = self.ui.watch_index(node) else {
                    restore(app);
                    return;
                };
                let expr = self.state.watches[index].clone();
                if !set_expr {
                    restore(app);
                    ide.set_status(app, format!("{} cannot assign to a watch expression (no setExpression): change the variable in Locals instead.", kind.name()));
                    return;
                }
                let value = edited_value_of_watch(text, &expr);
                let tag = self.tag(Tag::SetValue {
                    pane,
                    node,
                    name: expr.clone(),
                    type_name: None,
                    old: old.to_string(),
                });
                if let Some(s) = self.session.as_mut() {
                    s.set_expression(&expr, &value, frame, tag);
                }
            }
        }
    }

    /// The `variablesReference` holding `node`'s variable: its parent's,
    /// or the scope's for a top-level local.
    fn container_of(&self, app: &App, pane: panes::Pane, node: NodeId) -> i64 {
        let (tree, vars) = match pane {
            panes::Pane::Locals => (self.ui.locals, &self.ui.local_vars),
            panes::Pane::Watches => (self.ui.watches, &self.ui.watch_vars),
        };
        let parent = tree.and_then(|t| app[t].items().get(node).and_then(|n| n.parent()));
        match parent {
            Some(p) => match vars.get(&p) {
                Some(v) => v.reference,
                // A scope node (Registers, Statics), or a watch's row.
                None => tree
                    .and_then(|t| app[t].items().get(p))
                    .map_or(0, |n| n.data as i64),
            },
            None => self.ui.locals_scope_ref,
        }
    }

    /// Copies the selected Locals value to the clipboard.
    pub(super) fn copy_selected_value(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(v) = self.selected_local(app) else {
            return;
        };
        app.set_clipboard_text(&v.value);
        ide.set_status(app, format!("Copied {}'s value.", v.name));
    }

    /// The variable of the selected Locals row.
    pub(super) fn selected_local(&self, app: &App) -> Option<Variable> {
        let t = self.ui.locals?;
        let n = app[t].selected()?;
        self.ui.local_vars.get(&n).cloned()
    }

    /// Selects Locals' row of variable `name`, as the adapter or the
    /// language names it (tests; the user clicks it).
    pub fn select_local(&mut self, app: &mut App, name: &str) -> bool {
        let Some(t) = self.ui.locals else {
            return false;
        };
        let Some(n) = self
            .ui
            .local_vars
            .iter()
            .find(|(_, v)| v.name == name)
            .or_else(|| {
                self.ui
                    .local_vars
                    .iter()
                    .find(|(_, v)| self.displayed_local(&v.name) == name)
            })
            .map(|(n, _)| *n)
        else {
            return false;
        };
        app[t].set_selected(Some(n));
        true
    }

    /// The node of Locals' variable `name`, as the adapter or the language
    /// names it (tests).
    pub fn local_node(&self, name: &str) -> Option<NodeId> {
        self.ui
            .local_vars
            .iter()
            .find(|(_, v)| v.name == name)
            .or_else(|| {
                self.ui
                    .local_vars
                    .iter()
                    .find(|(_, v)| self.displayed_local(&v.name) == name)
            })
            .map(|(n, _)| *n)
    }

    // ---- data breakpoints ------------------------------------------------------------------

    /// Break When Value Changes on the selected Locals variable.
    pub(super) fn break_when_value_changes(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(s) = self
            .session
            .as_ref()
            .filter(|_| self.phase == Phase::Paused)
        else {
            ide.set_status(app, "Data breakpoints are set on a paused program's variables: stop at a breakpoint, select a variable in Locals, then Break When Value Changes.");
            return;
        };
        if !s.supports("supportsDataBreakpoints") {
            ide.set_status(
                app,
                format!(
                    "{} has no data breakpoints (CodeLLDB and lldb-dap have).",
                    s.kind().name()
                ),
            );
            return;
        }
        let Some(v) = self.selected_local(app) else {
            ide.set_status(
                app,
                "Select a variable in Locals first, then Break When Value Changes.",
            );
            return;
        };
        let container = self
            .ui
            .locals
            .and_then(|t| app[t].selected())
            .map(|n| self.container_of(app, panes::Pane::Locals, n))
            .unwrap_or(self.ui.locals_scope_ref);
        let name = v.evaluate_name.clone().unwrap_or(v.name.clone());
        self.request_data_breakpoint(Some(container), &v.name, &name, None);
    }

    /// Asks whether `name` (of container `reference`; `None`: `name` is an
    /// expression in the selected frame) can be watched.
    pub fn request_data_breakpoint(
        &mut self,
        reference: Option<i64>,
        name: &str,
        shown: &str,
        saved: Option<u64>,
    ) {
        let frame = self.frame_id();
        let tag = self.tag(Tag::DataInfo {
            name: shown.to_string(),
            saved,
        });
        if let Some(s) = self.session.as_mut() {
            s.data_breakpoint_info(reference, name, frame, tag);
        }
    }

    /// The paused frame's locals arrived: the project's data breakpoints
    /// not set yet this session, set in this frame's function, are set now
    /// (by the local's name, else as an expression).
    pub(super) fn arm_saved_data_breakpoints(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        locals: &[Variable],
    ) {
        if self
            .session
            .as_ref()
            .is_none_or(|s| !s.supports("supportsDataBreakpoints"))
        {
            if self.arm_continue {
                self.finish_arming(ide, app);
            }
            return;
        }
        // Stopped by a hidden breakpoint: in one of their functions,
        // whatever the frame shown is called (it may be a caller).
        let arming = self.arm_continue;
        let in_stack = |f: &String| self.frames.iter().any(|fr| fr.name == *f);
        let waiting: Vec<(u64, String)> = self
            .data_bps
            .iter()
            .filter(|d| {
                d.enabled
                    && !d.armed()
                    && !self.arm_tried.contains(&d.id)
                    && (arming || d.function.as_ref().is_none_or(in_stack))
            })
            .map(|d| (d.id, d.name.clone()))
            .collect();
        if waiting.is_empty() {
            if self.arm_continue {
                self.finish_arming(ide, app);
            }
            return;
        }
        let scope = self.ui.locals_scope_ref;
        self.arm_pending += waiting.len();
        for (id, name) in waiting {
            self.arm_tried.push(id);
            match locals
                .iter()
                .find(|v| v.name == name || v.evaluate_name.as_deref() == Some(name.as_str()))
            {
                Some(v) if scope != 0 => {
                    self.request_data_breakpoint(Some(scope), &v.name.clone(), &name, Some(id))
                }
                _ => self.request_data_breakpoint(None, &name, &name, Some(id)),
            }
        }
    }

    pub(super) fn data_info_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        name: &str,
        saved: Option<u64>,
        result: Result<DataBreakpointInfo, String>,
    ) {
        let info = match result {
            Ok(DataBreakpointInfo {
                data_id: Some(id),
                description,
                ..
            }) => Ok((id, description)),
            Ok(info) => Err(if info.description.is_empty() {
                "the adapter says no".into()
            } else {
                info.description
            }),
            Err(e) => Err(e),
        };
        // The project's data breakpoint, set again this session.
        if let Some(saved) = saved {
            self.arm_pending = self.arm_pending.saturating_sub(1);
            if let Some(d) = self
                .data_bps
                .iter_mut()
                .find(|d| d.id == saved && !d.armed())
            {
                match info {
                    Ok((id, description)) => {
                        (d.data_id, d.description, d.message) = (id, description, None);
                        self.console_line(ide, app, &format!("Data breakpoint on {name} set again: the program stops when it changes."));
                        self.send_data_breakpoints();
                    }
                    Err(e) => d.message = Some(format!("waits for {name} to be in scope: {e}")),
                }
                self.refresh_breakpoints_pane(ide, app);
            }
            if self.arm_pending == 0 && self.arm_continue {
                self.finish_arming(ide, app);
            }
            return;
        }
        match info {
            Ok((id, description)) => {
                if self.data_bps.iter().any(|d| d.data_id == id) {
                    ide.set_status(app, format!("{name} is watched already."));
                    return;
                }
                let function = self.selected_frame().map(|f| f.name.clone());
                // The project's one on it, not set yet this session: set now.
                if let Some(d) = self
                    .data_bps
                    .iter_mut()
                    .find(|d| !d.armed() && d.name == name && d.function == function)
                {
                    (d.data_id, d.description, d.message, d.enabled) =
                        (id, description, None, true);
                    self.send_data_breakpoints();
                    self.data_bps_changed(ide, app);
                    ide.set_status(app, format!("The program stops when {name} changes."));
                    return;
                }
                let next = self
                    .data_bps
                    .iter()
                    .map(|d| d.id + 1)
                    .max()
                    .unwrap_or(DATA_IDS);
                self.data_bps.push(DataBp {
                    id: next,
                    name: name.to_string(),
                    function,
                    description,
                    data_id: id,
                    enabled: true,
                    verified: None,
                    message: None,
                });
                self.send_data_breakpoints();
                self.data_bps_changed(ide, app);
                ide.set_status(app, format!("The program stops when {name} changes (Breakpoints lists it; the project keeps it and sets it again when a later session stops in this function)."));
            }
            Err(e) => ide.set_status(app, format!("{name} cannot be watched: {e}")),
        }
    }

    /// Stopped only to set data breakpoints again: the hidden breakpoints
    /// go (each function is stopped in once) and the program goes on.
    fn finish_arming(&mut self, ide: &mut Ide, app: &mut App) {
        self.arm_continue = false;
        // Every waiting one had its chance: no hidden breakpoint stops again.
        let waiting: Vec<u64> = self
            .data_bps
            .iter()
            .filter(|d| !d.armed())
            .map(|d| d.id)
            .collect();
        self.arm_tried.extend(waiting);
        self.resend_function_breakpoints();
        let t = self.thread_id;
        if let Some(s) = self
            .session
            .as_mut()
            .filter(|_| self.phase == Phase::Paused)
        {
            s.continue_(t);
            self.resumed(ide, app);
        }
    }

    /// The function breakpoints again (the hidden ones follow the data
    /// breakpoints).
    pub(super) fn resend_function_breakpoints(&mut self) {
        let list = self.user_function_breakpoints();
        if let Some(s) = self.session.as_mut() {
            s.set_user_function_breakpoints(list);
        }
    }

    /// The data breakpoints changed: the project keeps them (and the hidden
    /// breakpoints that set them again follow).
    pub(super) fn data_bps_changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.state.data = self
            .data_bps
            .iter()
            .map(|d| crate::debug::breakpoints::DataBpSetting {
                name: d.name.clone(),
                function: d.function.clone(),
                enabled: d.enabled,
            })
            .collect();
        self.save_state(ide, app);
        self.resend_function_breakpoints();
        self.refresh_breakpoints_pane(ide, app);
    }

    /// Sends the enabled data breakpoints set this session.
    pub(super) fn send_data_breakpoints(&mut self) {
        let list: Vec<DataBreakpoint> = self
            .data_bps
            .iter()
            .filter(|d| d.enabled && d.armed())
            .map(|d| DataBreakpoint {
                data_id: d.data_id.clone(),
                access_type: "write".into(),
                condition: None,
                hit_condition: None,
            })
            .collect();
        if let Some(s) = self
            .session
            .as_mut()
            .filter(|s| s.supports("supportsDataBreakpoints"))
        {
            s.set_data_breakpoints(list);
        }
    }

    // ---- function breakpoints -------------------------------------------------------------

    /// Debug > Breakpoints > New Function Breakpoint.
    pub(super) fn new_function_breakpoint(&mut self, ide: &mut Ide, app: &mut App) {
        let initial = selection_or_word(ide, app);
        let Some(name) = input_dialog(
            app,
            "New Function Breakpoint",
            "Break when this function is called (its name, e.g. parse, or with its path: my_crate::parser::parse):",
            &initial,
        ) else {
            return;
        };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some(s) = self.session.as_ref().filter(|s| {
            s.state() != SessionState::Ended && !s.supports("supportsFunctionBreakpoints")
        }) {
            ide.set_status(
                app,
                format!(
                    "{} has no function breakpoints; it is kept for adapters that have.",
                    s.kind().name()
                ),
            );
        } else {
            ide.set_status(
                app,
                format!("The program stops when {name} is called (Breakpoints lists it)."),
            );
        }
        self.add_function_breakpoint(ide, app, &name);
    }

    /// Adds a function breakpoint on `name`; its id.
    pub fn add_function_breakpoint(&mut self, ide: &mut Ide, app: &mut App, name: &str) -> u64 {
        let id = self.state.add_function(name);
        self.functions_changed(ide, app);
        ide.show_page(app, PAGE_BREAKPOINTS);
        id
    }

    /// The function breakpoints changed: save, tell the adapter, repaint.
    pub(super) fn functions_changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.save_state(ide, app);
        let list = self.user_function_breakpoints();
        if let Some(s) = self.session.as_mut() {
            s.set_user_function_breakpoints(list);
        }
        self.refresh_breakpoints_pane(ide, app);
        self.update_commands(ide, app);
    }

    // ---- any kind of breakpoint (the Breakpoints pane) ------------------------------------

    pub(super) fn set_any_breakpoint_enabled(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        id: u64,
        on: bool,
    ) {
        if id >= INSTR_IDS {
            if let Some(b) = self.instr_bps.iter_mut().find(|b| b.id == id) {
                b.enabled = on;
            }
            self.instruction_breakpoints_changed(ide, app);
        } else if id >= DATA_IDS {
            if let Some(d) = self.data_bps.iter_mut().find(|d| d.id == id) {
                d.enabled = on;
            }
            self.send_data_breakpoints();
            self.data_bps_changed(ide, app);
        } else if id >= FUNCTION_IDS {
            if let Some(f) = self.state.function_mut(id) {
                f.enabled = on;
            }
            self.functions_changed(ide, app);
        } else {
            self.set_breakpoint_enabled(ide, app, id, on);
        }
    }

    pub fn delete_any_breakpoint(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if id >= INSTR_IDS {
            self.instr_bps.retain(|b| b.id != id);
            self.instruction_breakpoints_changed(ide, app);
        } else if id >= DATA_IDS {
            self.data_bps.retain(|d| d.id != id);
            self.send_data_breakpoints();
            self.data_bps_changed(ide, app);
        } else if id >= FUNCTION_IDS {
            self.state.functions.retain(|f| f.id != id);
            self.functions_changed(ide, app);
        } else {
            self.delete_breakpoint(ide, app, id);
        }
    }

    pub(super) fn any_properties_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if id >= INSTR_IDS {
            ide.set_status(app, "An instruction breakpoint stops when that instruction runs: its check box turns it off, Delete removes it (or click its dot in the Disassembly).");
        } else if id >= DATA_IDS {
            ide.set_status(app, "A data breakpoint stops whenever its value changes: its check box turns it off, Delete removes it (the project keeps it between sessions).");
        } else if id >= FUNCTION_IDS {
            self.function_properties_dialog(ide, app, id);
        } else {
            self.properties_dialog(ide, app, id);
        }
    }

    /// A Breakpoints row edited in place (F2): its condition, hit count
    /// and log message from the text.
    pub fn breakpoint_row_edited(&mut self, ide: &mut Ide, app: &mut App, id: u64, text: &str) {
        let (cond, hit, log) = panes::parse_breakpoint_row(text);
        if id >= FUNCTION_IDS {
            if let Some(f) = self.state.function_mut(id) {
                f.condition = cond;
                f.hit_condition = hit;
            }
            self.functions_changed(ide, app);
        } else if let Some(b) = self.state.breakpoints.get(id).cloned() {
            self.set_breakpoint_properties(ide, app, id, b.enabled, (&cond, &hit, &log));
        }
        ide.set_status(app, "Breakpoint changed.");
    }

    // ---- capabilities ----------------------------------------------------------------------

    /// The adapter said what it can: the commands follow, its exception
    /// filters are kept for Exception Settings.
    pub(super) fn capabilities_changed(&mut self, ide: &mut Ide, app: &mut App) {
        // No data breakpoints in this adapter: no hidden breakpoints for them.
        if self.data_bps.iter().any(|d| !d.armed())
            && self
                .session
                .as_ref()
                .is_some_and(|s| !s.supports("supportsDataBreakpoints"))
        {
            self.resend_function_breakpoints();
        }
        let Some(filters) = self.session.as_ref().map(|s| s.exception_filters()) else {
            return;
        };
        if !filters.is_empty() && filters != self.state.known_filters {
            self.state.known_filters = filters;
            self.save_state(ide, app);
        }
        self.update_commands(ide, app);
    }
}

/// The locals whose source name differs from the adapter's: `(source,
/// adapter)`.  A source name two locals share (Nim numbers shadowing
/// locals `count_1`, `count_2`) is left out: which one is meant is not
/// known, and the adapter's own name still works.
pub fn local_aliases<'a>(
    names: impl Iterator<Item = &'a str>,
    source_name: impl Fn(&str) -> String,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut shared: Vec<String> = Vec::new();
    for n in names {
        let s = source_name(n);
        if s == n {
            continue;
        }
        if out.iter().any(|(x, _)| *x == s) {
            shared.push(s);
        } else {
            out.push((s, n.to_string()));
        }
    }
    out.retain(|(s, _)| !shared.contains(s));
    out
}

/// `expr` with each identifier that is a local's source name replaced by
/// the adapter's name for it.  Field accesses (`p.count`), strings and
/// names that are part of longer words are left alone.
pub fn translate_names(expr: &str, aliases: &[(String, String)]) -> String {
    if aliases.is_empty() {
        return expr.to_string();
    }
    let chars: Vec<char> = expr.chars().collect();
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(expr.len());
    let (mut i, mut quote) = (0, None::<char>);
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == q {
                quote = None;
            }
            i += 1;
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            out.push(c);
            i += 1;
        } else if ident(c) && !c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && ident(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let after_dot = chars[..start].iter().rev().find(|c| !c.is_whitespace()) == Some(&'.');
            match aliases.iter().find(|(s, _)| *s == word) {
                Some((_, real)) if !after_dot => out.push_str(real),
                _ => out.push_str(&word),
            }
        } else if c.is_ascii_digit() {
            // A number (`0x1f`, `1e5`) is not a name.
            while i < chars.len() && ident(chars[i]) {
                out.push(chars[i]);
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The value typed into a watch's row (`expr = value   (type)` or just
/// the value).
pub fn edited_value_of_watch(text: &str, expr: &str) -> String {
    let t = text
        .strip_prefix(expr)
        .map(|r| r.trim_start())
        .and_then(|r| r.strip_prefix('='))
        .unwrap_or(text);
    let t = match t.rfind("   (") {
        Some(i) if t.ends_with(')') => &t[..i],
        _ => t,
    };
    t.trim().to_string()
}

impl panes::Panes {
    /// Whether `node` is a watch's own row.
    pub(super) fn watch_nodes_contains(&self, node: NodeId) -> bool {
        self.watch_index(node).is_some()
    }
    pub(super) fn watch_index(&self, node: NodeId) -> Option<usize> {
        self.watch_nodes_list().iter().position(|n| *n == node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_never_reads_as_paused_with_empty_parentheses() {
        use super::super::plain_stop_reason as why;
        // CodeLLDB gives the stop after a Set Next Statement no reason.
        assert_eq!(why("", true), "set next statement");
        assert_eq!(why("goto", false), "set next statement");
        assert_eq!(why("  ", false), "paused");
        assert_eq!(why("", false), "paused");
        // An adapter's own word stays.
        assert_eq!(why("restart", true), "restart");
        assert_eq!(why("data breakpoint", false), "data breakpoint");
    }

    #[test]
    fn edited_value_strips_name_and_type() {
        assert_eq!(panes::edited_value("x = 43   (i32)", Some("i32")), "43");
        assert_eq!(panes::edited_value("43", Some("i32")), "43");
        assert_eq!(panes::edited_value("s = \"a = b\"", None), "\"a = b\"");
        assert_eq!(edited_value_of_watch("x + 0 = 7   (i32)", "x + 0"), "7");
        assert_eq!(edited_value_of_watch("7", "x"), "7");
    }

    #[test]
    fn expressions_are_translated_from_source_names_to_the_adapters_names() {
        // A language's source names to the adapter's (Nim's `count` is `count_1`), in typed or hovered expressions.
        let nim = |n: &str| match n.rsplit_once('_') {
            Some((base, d))
                if !base.is_empty()
                    && !d.is_empty()
                    && d.chars().all(|c| c.is_ascii_digit())
                    && !base.ends_with('_') =>
            {
                base.to_string()
            }
            _ => n.to_string(),
        };
        let aliases = local_aliases(
            ["count_1", "total_2", "name", "dup_1", "dup_2"].into_iter(),
            nim,
        );
        assert_eq!(
            aliases,
            [
                ("count".to_string(), "count_1".to_string()),
                ("total".to_string(), "total_2".to_string())
            ],
            "a shared source name and an unchanged one are left out"
        );
        assert_eq!(
            translate_names("count + total * 2", &aliases),
            "count_1 + total_2 * 2"
        );
        assert_eq!(
            translate_names(
                "p.count + counter + count1 + \"count\" + 'count' + 0x1f",
                &aliases
            ),
            "p.count + counter + count1 + \"count\" + 'count' + 0x1f",
            "fields, longer words, strings and numbers stay"
        );
        assert_eq!(
            translate_names("items[count].total", &aliases),
            "items[count_1].total"
        );
        assert_eq!(translate_names("count", &[]), "count");
    }

    #[test]
    fn breakpoint_rows_parse_condition_hit_count_and_log_message() {
        assert_eq!(
            panes::parse_breakpoint_row("src/main.rs:5  when i > 3  hit count 2"),
            ("i > 3".into(), "2".into(), String::new())
        );
        assert_eq!(
            panes::parse_breakpoint_row("src/main.rs:5  logs \"i = {i}\"  (disabled)"),
            (String::new(), String::new(), "i = {i}".into())
        );
        assert_eq!(
            panes::parse_breakpoint_row("src/main.rs:5"),
            (String::new(), String::new(), String::new())
        );
    }

    #[test]
    fn an_unresolved_breakpoint_message_names_the_found_location() {
        let m = r"Breakpoint at C:\Users\A12345~1\p\src\main.rs:12 could not be resolved, but a valid location was found at C:\Users\A12345678\p\src\main.rs:12";
        assert_eq!(
            found_location(m),
            Some(PathBuf::from(r"C:\Users\A12345678\p\src\main.rs"))
        );
        assert_eq!(found_location("Resolved locations: 1"), None);
    }
}
