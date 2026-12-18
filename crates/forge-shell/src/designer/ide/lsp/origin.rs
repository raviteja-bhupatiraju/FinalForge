use super::*;

#[derive(Clone, Debug)]
pub struct RequestOrigin {
    pub path: PathBuf,
    pub editor: ComponentId,
    pub version: u64,
    pub pos: TextPos,
    pub popup_epochs: (u64, u64),
}

impl Ide {
    pub(super) fn supersede_navigation(&mut self) {
        for session in std::iter::once(&mut self.lsp).chain(self.lsp_parked.iter_mut()) {
            session
                .pending
                .retain(|_, p| !matches!(p, Pending::Definition { .. } | Pending::Links { .. }));
        }
    }

    pub(super) fn navigation_response_current(&self, app: &App, origin: &RequestOrigin) -> bool {
        self.response_editor(app, origin)
            .is_some_and(|editor| self.active_editor(app) == Some(editor))
    }

    pub(super) fn request_origin(
        &self,
        app: &App,
        editor: ComponentId,
        pos: TextPos,
    ) -> Option<RequestOrigin> {
        let i = self.doc_of_editor(editor)?;
        Some(RequestOrigin {
            path: self.docs[i].path.clone(),
            editor,
            version: app[self.docs[i].editor].version(),
            pos,
            popup_epochs: app[self.docs[i].editor].popup_request_epochs(),
        })
    }

    pub(super) fn response_editor(
        &self,
        app: &App,
        origin: &RequestOrigin,
    ) -> Option<Handle<CodeEdit>> {
        let i = self.doc_of_editor(origin.editor)?;
        let doc = &self.docs[i];
        (workspace::same_path(&doc.path, &origin.path)
            && app[doc.editor].version() == origin.version
            && app.is_showing(doc.editor.id()))
        .then_some(doc.editor)
    }
}
