//! The designer's live data (`crate::designer::livedata`): View > Live
//! Data and its tool button, datasets opened when `Active` is set in the
//! Object Inspector, open errors told without a dialog, and the data
//! modules a form refers to loaded beside it.

use super::*;
use crate::designer::livedata;

thread_local! {
    static ERRORS: std::cell::RefCell<livedata::ErrorWatch> = std::cell::RefCell::new(livedata::ErrorWatch::default());
}

impl Ide {
    /// Live data as the settings say (on unless turned off).
    pub fn apply_live_data(&mut self, app: &mut App) {
        // DB-04: a dataset connects to the databases the form names and runs its SQL: only
        // in a trusted workspace.
        let trusted = self.workspace_trusted();
        let on = !self.settings.no_live_data && trusted;
        ccl::livedata::set_enabled(app, on);
        self.set_toggle(app, IdeCommand::ToggleLiveData, on);
        if !trusted && !self.settings.no_live_data && self.project_root.is_some() {
            self.set_status(app, "Live data is off: this folder is not trusted.");
        }
    }

    /// Whether the designer shows live data.
    pub fn live_data(&self) -> bool {
        ccl::livedata::enabled()
    }

    /// File > Database > Live Data in the Designer.
    pub fn toggle_live_data(&mut self, app: &mut App) {
        let on = !ccl::livedata::enabled();
        if on
            && !self.require_workspace_trust(
                app,
                "Showing live data (it connects to the databases the forms name)",
            )
        {
            return;
        }
        self.settings.no_live_data = !on;
        self.save_settings(app);
        ccl::livedata::set_enabled(app, on);
        self.set_toggle(app, IdeCommand::ToggleLiveData, on);
        // The datasets open or close now, not on the next idle cycle.
        if let Some(root) = self.design_root {
            for ds in livedata::designed_data_sets(app, root) {
                let _ = ccl::db::with_data_set(app, ds, |app, d| {
                    ccl::db::sync_active(app, d);
                    Ok(())
                });
            }
            ccl::db::sync_bindings(app);
        }
        app.sync();
        let active = self
            .design_root
            .is_some_and(|r| livedata::any_active(app, r));
        let msg = match (on, active) {
            (true, true) => {
                "Live data: the form's open datasets show their rows (nothing is written back or saved)."
            }
            (true, false) => {
                "Live data is on: set a dataset's Active to True to see its rows in the designer."
            }
            (false, _) => {
                "Live data is off: datasets stay closed in the designer (Active is kept for the program)."
            }
        };
        self.set_status(app, msg);
    }

    /// After an Object Inspector edit of `path` on `ids`: a dataset whose
    /// `Active` became True opens at once, or says why not.
    pub fn live_data_edited(&mut self, app: &mut App, ids: &[ComponentId], path: &str) {
        if !path.eq_ignore_ascii_case("Active") {
            return;
        }
        for &id in ids {
            let active = app
                .get_dyn(id)
                .filter(|c| c.as_data_set().is_some())
                .and_then(|c| c.get_prop("Active"))
                .and_then(|v| v.as_bool());
            if active != Some(true) {
                continue;
            }
            if !self.require_workspace_trust(
                app,
                "Showing live data (it connects to the databases the forms name)",
            ) {
                continue;
            }
            let name = app
                .get_dyn(id)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            match livedata::open_now(app, id) {
                Ok(()) if !ccl::livedata::enabled() => self.set_status(app, format!("{name}.Active = True: it opens when the program runs (Live Data is off in the designer).")),
                Ok(()) => {
                    let n = ccl::db::data_set(app, id).map_or(0, |c| c.record_count());
                    self.set_status(app, format!("{name} is open: {n} record(s) shown in the designer (nothing is written back)."));
                }
                Err(e) => {
                    ERRORS.with(|w| w.borrow_mut().note(&name, &e));
                    self.live_data_error(app, &format!("{name}: {e}"));
                }
            }
        }
    }

    /// Datasets that failed to open on their own (a form loaded with
    /// `Active = True`), told once each.
    pub fn live_data_idle(&mut self, app: &mut App) {
        let Some(root) = self.design_root.filter(|_| ccl::livedata::enabled()) else {
            return;
        };
        let errors = ERRORS.with(|w| w.borrow_mut().new_errors(app, root));
        for e in errors {
            self.live_data_error(app, &e);
        }
    }

    /// An open error: on the status bar and in Messages, never a dialog.
    pub fn live_data_error(&mut self, app: &mut App, text: &str) {
        let msg = format!("Could not open {text} (left closed)");
        self.add_message(app, format!("[live data] {msg}"), None);
        self.set_status(app, msg);
    }

    /// Before `path` is loaded into the designer: the data modules it
    /// refers to, from its project.
    pub fn live_data_before_load(&mut self, app: &mut App, path: &str) {
        let p = std::path::Path::new(path);
        // The project (the folder with Cargo.toml above it), else its folder.
        let cargo = p
            .ancestors()
            .skip(1)
            .take(6)
            .find(|d| d.join("Cargo.toml").is_file())
            .map(|d| d.to_path_buf());
        let dir = self
            .project_root
            .clone()
            .filter(|r| p.starts_with(r))
            .or(cargo)
            .or_else(|| p.parent().map(|d| d.to_path_buf()));
        let Some(dir) = dir else { return };
        // DB-04: a form from a folder that is not trusted (also inside a trusted workspace)
        // must not open its datasets; live data is back once a trusted form loads.
        if !self.path_trusted(&dir) {
            if ccl::livedata::enabled() {
                ccl::livedata::set_enabled(app, false);
                self.set_toggle(app, IdeCommand::ToggleLiveData, false);
            }
            self.set_status(
                app,
                format!("Live data is off: {} is not trusted.", dir.display()),
            );
        } else if !ccl::livedata::enabled() && !self.settings.no_live_data {
            self.apply_live_data(app);
        }
        livedata::prepare_load(app, p, &dir, self.design_root);
    }
}
