//! Logoff, shutdown and an installer's restart manager (WIN32-03).
//!
//! Windows asks "may the session end?" and needs the answer at once, before the
//! application's event loop can run a dialog.  So the veto is set in advance: while
//! a code tab or the form has unsaved changes, the widgetset holds a "shutdown
//! blocker" ([`ccl::App::set_session_end_blocker`]), and a clean IDE never blocks.
//! When the veto fires, `OnQueryEndSession` brings the window to the front and runs
//! the same Save / Don't Save / Cancel questions as closing the window.

use std::cell::Cell;

use super::*;

/// The text Windows shows next to the blocked shutdown.
const REASON: &str = "Final Forge has unsaved files.";

thread_local! {
    /// Whether the blocker is set at the widgetset now.
    static BLOCKING: Cell<bool> = const { Cell::new(false) };
}

impl Ide {
    /// Whether anything here has unsaved changes (a code tab or the form).
    pub fn has_unsaved_work(&mut self, app: &mut App) -> bool {
        if self
            .docs
            .iter()
            .any(|d| !d.view && app[d.editor].modified())
        {
            return true;
        }
        self.with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false)
    }

    /// Keeps the widgetset's session blocker in step with [`Ide::has_unsaved_work`]
    /// (called from idle; only a change reaches the widgetset).
    pub fn session_blocker_idle(&mut self, app: &mut App) {
        let want = self.has_unsaved_work(app);
        if BLOCKING.with(|b| b.replace(want)) != want {
            app.set_session_end_blocker(want.then_some(REASON));
        }
    }

    /// `OnQueryEndSession`: the system asked to end the session while the blocker was
    /// set.  Shows the window and runs the close questions; when they are all
    /// answered the blocker goes and the IDE exits, so the session can end.
    pub fn query_end_session(&mut self, app: &mut App) {
        if !self.has_unsaved_work(app) {
            return;
        }
        app.bring_to_front(self.component_id());
        if self.confirm_discard(app) && self.confirm_close_docs(app) {
            BLOCKING.with(|b| b.set(false));
            app.set_session_end_blocker(None);
            self.save_layout(app);
            self.feature_event(app, &IdeEvent::Shutdown);
            self.shutdown_jobs();
            app.terminate();
        }
    }
}

/// Hooks `OnQueryEndSession` and `OnEndSession` of the application to `ide`.  The end of the
/// session (Windows logoff and shutdown; on Unix SIGTERM and SIGHUP once the program calls
/// `ccl::lifecycle::handle_term_signals`) runs the IDE's exit sequence, as closing the window
/// does: layout, features (a dev container stops), jobs.
pub fn install(app: &mut App, ide: ComponentId) {
    app.events.on_query_end_session.add(move |app, _| {
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.query_end_session(app));
    });
    app.events.on_end_session.add(move |app, _| {
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.shutdown(app));
    });
}
