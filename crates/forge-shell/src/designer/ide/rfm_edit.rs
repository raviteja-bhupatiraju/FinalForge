//! `.rfm` text in the IDE (the form's text tab, and `.rfm` files in code
//! tabs): completion and diagnostics from [`rfm_assist`](crate::designer::rfm_assist).

use std::path::Path;

use super::*;
use crate::designer::rfm_assist;
use ccl::extra::{CodeEdit, TextPos};

/// Whether `path` is a form file: `.rfm`, or a Lazarus `.lfm` (the same
/// format, opened and saved as it is).
pub fn is_rfm(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rfm") || e.eq_ignore_ascii_case("lfm"))
}

/// How long an `.rfm` editor must rest before it is linted.
const LINT_DELAY: std::time::Duration = std::time::Duration::from_millis(200);

thread_local! {
    /// The `.rfm` editors waiting to be linted, with when.
    static LINT_DUE: std::cell::RefCell<Vec<(ComponentId, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Ide {
    /// Whether `editor` holds `.rfm` text.
    pub fn is_rfm_editor(&self, editor: ComponentId) -> bool {
        self.rfm_memo.is_some_and(|m| m.id() == editor)
            || self
                .doc_of_editor(editor)
                .is_some_and(|i| is_rfm(&self.docs[i].path))
    }

    /// Completion at the caret of an `.rfm` editor.
    pub fn rfm_complete(&mut self, app: &mut App, editor: ComponentId) {
        let Some(e) = app.get::<CodeEdit>(editor) else {
            return;
        };
        let lines: Vec<String> = (0..e.line_count()).map(|l| e.line_text(l)).collect();
        let pos = e.caret();
        // The form's file: the tab's, else the designed form's.
        let file = self
            .doc_of_editor(editor)
            .map(|i| self.docs[i].path.clone())
            .or_else(|| {
                self.with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()
                    .map(std::path::PathBuf::from)
            });
        let units = file.map_or(crate::lang::default_units(), |f| {
            crate::lang::form_units_for(&f)
        });
        let Some((col, entries)) = rfm_assist::completions_for(app, &lines, pos, units) else {
            return;
        };
        if let Some(e) = app.get_mut::<CodeEdit>(editor) {
            e.show_completions(TextPos::new(pos.line, col), entries);
        }
    }

    /// An `.rfm` editor changed: its lint is due shortly (typing in a burst lints once).
    pub fn rfm_lint(&mut self, _app: &mut App, editor: ComponentId) {
        let due = std::time::Instant::now() + LINT_DELAY;
        LINT_DUE.with(|l| {
            let mut l = l.borrow_mut();
            match l.iter_mut().find(|(e, _)| *e == editor) {
                Some(x) => x.1 = due,
                None => l.push((editor, due)),
            }
        });
    }

    /// Called on every idle tick: lints the editors whose burst of typing is over.
    pub fn rfm_lint_idle(&mut self, app: &mut App) {
        let now = std::time::Instant::now();
        let ready: Vec<ComponentId> = LINT_DUE.with(|l| {
            let mut l = l.borrow_mut();
            let ready = l
                .iter()
                .filter(|(_, t)| *t <= now)
                .map(|(e, _)| *e)
                .collect();
            l.retain(|(_, t)| *t > now);
            ready
        });
        for editor in ready {
            self.rfm_lint_now(app, editor);
        }
    }

    /// Marks what in an `.rfm` editor's text would not load.
    pub fn rfm_lint_now(&mut self, app: &mut App, editor: ComponentId) {
        let Some(text) = app.get::<CodeEdit>(editor).map(|e| e.text()) else {
            return;
        };
        let d = rfm_assist::lint(app, &text);
        if let Some(e) = app.get_mut::<CodeEdit>(editor) {
            e.set_diagnostics(d);
        }
    }

    /// Wires the form's text tab: completion, and diagnostics as it changes.
    pub fn wire_rfm_memo(&mut self, app: &mut App, memo: Handle<CodeEdit>) {
        let me = self.me();
        let e = &mut app[memo];
        e.on_completion_request.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.rfm_complete(app, sid));
            });
        });
        // A property put in: offer its values at once.
        e.on_completion_accepted.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.rfm_complete(app, sid));
            });
        });
        e.on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.rfm_lint(app, sid));
            });
        });
    }
}
