//! The Breakpoint Properties dialog: enabled, condition, hit count and
//! log message (a logpoint).

use super::*;
use ccl::stdctrls::{CheckBox, Label};

impl DebugFeature {
    /// Edits breakpoint `id` in a dialog.
    pub(super) fn properties_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        let Some(b) = self.state.breakpoints.get(id).cloned() else {
            return;
        };
        let f = app.create_form::<Form>();
        {
            let form = &mut app[f];
            let name = b
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            form.form
                .set_caption(format!("Breakpoint Properties - {name}:{}", b.line + 1));
            form.form.ctl.set_size(560, 300);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let me = f.id();
        let label = |app: &mut App, text: &str, y: i32| {
            let l = app.create_control::<Label>(Some(me), me);
            app[l].set_caption(text);
            app[l].ctl.set_position(12, y);
        };
        let edit = |app: &mut App, text: &str, hint: &str, y: i32| {
            let e = app.create_control::<Edit>(Some(me), me);
            app[e].ctl.set_bounds(150, y, 390, 23);
            app[e].set_text(text);
            app[e].set_text_hint(hint);
            e
        };
        let enabled = app.create_control::<CheckBox>(Some(me), me);
        app[enabled].ctl.set_caption("&Enabled");
        app[enabled].ctl.set_bounds(12, 12, 200, 22);
        app[enabled].set_checked(b.enabled);
        label(app, "&Condition:", 50);
        let cond = edit(
            app,
            &b.condition,
            "Stop only when this is true, e.g. i == 10 (empty: always)",
            46,
        );
        label(app, "&Hit count:", 86);
        let hit = edit(
            app,
            &b.hit_condition,
            "Stop on this hit, e.g. 5 (the adapter's syntax; empty: every hit)",
            82,
        );
        label(app, "&Log message:", 122);
        let log = edit(
            app,
            &b.log_message,
            "Print this instead of stopping (a logpoint); {x} prints x",
            118,
        );
        let note = app.create_control::<Label>(Some(me), me);
        app[note].set_caption("A log message makes it a logpoint: the program prints it to the Debug Console and goes on.");
        app[note].ctl.set_position(12, 158);
        let button = |app: &mut App, text: &str, x: i32| {
            let b = app.create_control::<Button>(Some(me), me);
            app[b].ctl.set_caption(text);
            app[b].ctl.set_bounds(x, 220, 90, 26);
            b
        };
        let ok = button(app, "OK", 254);
        let delete = button(app, "&Delete", 350);
        let cancel = button(app, "Cancel", 446);
        app[ok].modal_result = ModalResult::Ok;
        app[ok].default = true;
        app[delete].modal_result = ModalResult::Abort;
        app[cancel].modal_result = ModalResult::Cancel;
        app[cancel].cancel = true;
        app.sync();
        let r = app.show_modal(me);
        let values = (
            app[enabled].checked(),
            app[cond].text().to_string(),
            app[hit].text().to_string(),
            app[log].text().to_string(),
        );
        app.destroy(f);
        match r {
            ModalResult::Ok => self.set_breakpoint_properties(
                ide,
                app,
                id,
                values.0,
                (&values.1, &values.2, &values.3),
            ),
            ModalResult::Abort => self.delete_breakpoint(ide, app, id),
            _ => {}
        }
    }

    /// Edits function breakpoint `id`: its name, condition and hit count.
    pub(super) fn function_properties_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        let Some(b) = self.state.function(id).cloned() else {
            return;
        };
        let f = app.create_form::<Form>();
        {
            let form = &mut app[f];
            form.form
                .set_caption(format!("Function Breakpoint - {}", b.name));
            form.form.ctl.set_size(560, 250);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let me = f.id();
        let field = |app: &mut App, caption: &str, text: &str, hint: &str, y: i32| {
            let l = app.create_control::<Label>(Some(me), me);
            app[l].set_caption(caption);
            app[l].ctl.set_position(12, y + 4);
            let e = app.create_control::<Edit>(Some(me), me);
            app[e].ctl.set_bounds(150, y, 390, 23);
            app[e].set_text(text);
            app[e].set_text_hint(hint);
            e
        };
        let enabled = app.create_control::<CheckBox>(Some(me), me);
        app[enabled].ctl.set_caption("&Enabled");
        app[enabled].ctl.set_bounds(12, 12, 200, 22);
        app[enabled].set_checked(b.enabled);
        let name = field(
            app,
            "&Function:",
            &b.name,
            "The function's name, e.g. parse or my_crate::parse",
            44,
        );
        let cond = field(
            app,
            "&Condition:",
            &b.condition,
            "Stop only when this is true (empty: always)",
            80,
        );
        let hit = field(
            app,
            "&Hit count:",
            &b.hit_condition,
            "Stop on this call, e.g. 3 (empty: every call)",
            116,
        );
        let button = |app: &mut App, text: &str, x: i32| {
            let b = app.create_control::<Button>(Some(me), me);
            app[b].ctl.set_caption(text);
            app[b].ctl.set_bounds(x, 170, 90, 26);
            b
        };
        let ok = button(app, "OK", 254);
        let delete = button(app, "&Delete", 350);
        let cancel = button(app, "Cancel", 446);
        app[ok].modal_result = ModalResult::Ok;
        app[ok].default = true;
        app[delete].modal_result = ModalResult::Abort;
        app[cancel].modal_result = ModalResult::Cancel;
        app[cancel].cancel = true;
        app.sync();
        let r = app.show_modal(me);
        let values = (
            app[enabled].checked(),
            app[name].text().trim().to_string(),
            app[cond].text().trim().to_string(),
            app[hit].text().trim().to_string(),
        );
        app.destroy(f);
        match r {
            ModalResult::Ok => {
                if let Some(fb) = self.state.function_mut(id) {
                    fb.enabled = values.0;
                    if !values.1.is_empty() {
                        fb.name = values.1;
                    }
                    fb.condition = values.2;
                    fb.hit_condition = values.3;
                }
                self.functions_changed(ide, app);
            }
            ModalResult::Abort => self.delete_any_breakpoint(ide, app, id),
            _ => {}
        }
    }

    /// Debug > Exception Settings: the adapter's exception filters (kept
    /// with the project), each with a condition where the adapter takes
    /// one, and Break on Panic.
    pub(super) fn exception_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        let filters = match self
            .session
            .as_ref()
            .map(|s| s.exception_filters())
            .filter(|f| !f.is_empty())
        {
            Some(f) => f,
            None => self.state.known_filters.clone(),
        };
        let adapter = self
            .session
            .as_ref()
            .map(|s| s.kind().name().to_string())
            .unwrap_or_else(|| "the debug adapter".into());
        let f = app.create_form::<Form>();
        let rows = filters.len().max(1) as i32;
        {
            let form = &mut app[f];
            form.form.set_caption("Exception Settings");
            form.form.ctl.set_size(640, 190 + rows * 34);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let me = f.id();
        let note = app.create_control::<Label>(Some(me), me);
        app[note].set_caption(if filters.is_empty() {
            "No adapter has listed its exceptions yet: start debugging once, then open this again (CodeLLDB offers C++ throw and catch, and Rust panics).".to_string()
        } else {
            format!("Break when the program raises these ({adapter}'s exception filters; kept with the project):")
        });
        app[note].ctl.set_position(12, 12);
        let mut controls = Vec::new();
        let mut y = 40;
        for flt in &filters {
            let set = self
                .state
                .exceptions
                .iter()
                .find(|e| e.filter == flt.filter);
            let cb = app.create_control::<CheckBox>(Some(me), me);
            app[cb].ctl.set_caption(if flt.label.is_empty() {
                flt.filter.clone()
            } else {
                flt.label.clone()
            });
            app[cb].ctl.set_bounds(12, y, 260, 22);
            app[cb].set_checked(set.is_some_and(|s| s.enabled));
            if let Some(d) = &flt.description {
                app[cb].ctl.set_hint(d.clone());
                app[cb].ctl.set_show_hint(true);
            }
            let cond = flt.supports_condition.then(|| {
                let e = app.create_control::<Edit>(Some(me), me);
                app[e].ctl.set_bounds(280, y, 340, 23);
                app[e].set_text(set.map(|s| s.condition.as_str()).unwrap_or_default());
                app[e].set_text_hint(
                    flt.condition_description
                        .clone()
                        .unwrap_or_else(|| "Condition (empty: always)".into()),
                );
                e
            });
            controls.push((flt.filter.clone(), cb, cond));
            y += 34;
        }
        if filters.is_empty() {
            y += 34;
        }
        let panic = app.create_control::<CheckBox>(Some(me), me);
        app[panic]
            .ctl
            .set_caption("Break on &panic (Rust: rust_begin_unwind; Debug > Break on Panic)");
        app[panic].ctl.set_bounds(12, y + 6, 600, 22);
        app[panic].set_checked(Self::break_on_panic(ide));
        let button = |app: &mut App, text: &str, x: i32| {
            let b = app.create_control::<Button>(Some(me), me);
            app[b].ctl.set_caption(text);
            app[b].ctl.set_bounds(x, y + 50, 90, 26);
            b
        };
        let ok = button(app, "OK", 434);
        let cancel = button(app, "Cancel", 530);
        app[ok].modal_result = ModalResult::Ok;
        app[ok].default = true;
        app[cancel].modal_result = ModalResult::Cancel;
        app[cancel].cancel = true;
        app.sync();
        let r = app.show_modal(me);
        let chosen: Vec<crate::debug::ExceptionSetting> = controls
            .iter()
            .map(|(filter, cb, cond)| crate::debug::ExceptionSetting {
                filter: filter.clone(),
                enabled: app[*cb].checked(),
                condition: cond
                    .map(|e| app[e].text().trim().to_string())
                    .unwrap_or_default(),
            })
            .collect();
        let panic_on = app[panic].checked();
        app.destroy(f);
        if r == ModalResult::Ok {
            self.apply_exception_settings(ide, app, chosen, panic_on);
        }
    }

    /// Exception Settings' choices: kept with the project, sent to the
    /// adapter.
    pub fn apply_exception_settings(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        chosen: Vec<crate::debug::ExceptionSetting>,
        panic_on: bool,
    ) {
        for c in chosen {
            self.state.exceptions.retain(|e| e.filter != c.filter);
            self.state.exceptions.push(c);
        }
        self.save_state(ide, app);
        let options = self.state.exception_options();
        if let Some(s) = self.session.as_mut() {
            s.set_exception_options(options.clone());
        }
        if panic_on != Self::break_on_panic(ide) {
            self.execute(ide, app, BREAK_ON_PANIC);
        }
        let names: Vec<String> = options
            .iter()
            .map(|(f, c)| c.as_ref().map_or(f.clone(), |c| format!("{f} ({c})")))
            .collect();
        ide.set_status(
            app,
            if names.is_empty() {
                "Exception Settings: no exception filters on.".to_string()
            } else {
                format!("Exception Settings: breaks on {}.", names.join(", "))
            },
        );
    }
}
