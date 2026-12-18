use super::*;

pub struct CheckedPlan {
    pub plan: Plan,
    pub editor: Handle<CodeEdit>,
    pub version: u64,
    pub source: String,
}

pub(super) struct Guard {
    path: PathBuf,
    editor: Handle<CodeEdit>,
    version: u64,
    encoding: Encoding,
}

impl Guard {
    pub(super) fn valid(&self, ide: &Ide, app: &App) -> bool {
        ide.doc_index(&self.path)
            .is_some_and(|i| ide.docs[i].editor == self.editor)
            && app
                .get::<CodeEdit>(self.editor)
                .is_some_and(|e| e.version() == self.version && !e.read_only())
            && enc(ide) == self.encoding
    }
}

impl RefactorFeature {
    pub fn preview_checked_plan(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        request: CheckedPlan,
    ) -> bool {
        if self.has_preview() {
            ide.set_status(
                app,
                "A refactoring is already pending. Apply or discard that preview first.",
            );
            return false;
        }
        let paths = request.plan.edited_files();
        if paths.len() != 1 || request.plan.has_file_ops() {
            ide.set_status(
                app,
                "This preview entry accepts edits to one open source file.",
            );
            return false;
        }
        let guard = Guard {
            path: paths[0].to_path_buf(),
            editor: request.editor,
            version: request.version,
            encoding: enc(ide),
        };
        if !guard.valid(ide, app) || app[request.editor].text() != request.source {
            ide.set_status(
                app,
                "The source changed or is read-only. Use the original editor tab and search again.",
            );
            return false;
        }
        self.open_preview(ide, app, request.plan, Kind::Edits, Vec::new(), Vec::new());
        if self.session.is_some() {
            self.checked_preview = Some(guard);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "refactor_checked_tests.rs"]
mod tests;
