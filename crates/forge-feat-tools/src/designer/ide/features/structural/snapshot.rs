use super::*;

#[derive(Clone)]
pub(super) struct Snapshot {
    pub editor: Handle<CodeEdit>,
    pub path: PathBuf,
    pub root: Option<PathBuf>,
    pub version: u64,
    pub language: ccl::extra::CodeLanguage,
    pub encoding: crate::lsp::Encoding,
    pub source: std::sync::Arc<str>,
    pub query: String,
}

impl Snapshot {
    pub(super) fn capture(ide: &Ide, app: &App, query: String) -> Result<Self, engine::Error> {
        let editor = ide.active_editor(app).ok_or_else(|| {
            engine::Error::Language("Open a source file in an editor first.".into())
        })?;
        let path = ide
            .active_path(app)
            .ok_or_else(|| engine::Error::Language("The active editor has no file path.".into()))?;
        let e = &app[editor];
        if e.line_count() > 100_000 {
            return Err(engine::Error::Limit("100,000 source lines"));
        }
        let mut chars = e.line_count();
        for line in 0..e.line_count() {
            chars = chars.saturating_add(e.line_len(line));
            if chars > engine::MAX_SOURCE {
                return Err(engine::Error::Limit("2 MiB source"));
            }
        }
        let source = e.text();
        if source.len() > engine::MAX_SOURCE {
            return Err(engine::Error::Limit("2 MiB source"));
        }
        Ok(Self {
            editor,
            path,
            root: ide.project_root.clone(),
            version: e.version(),
            language: e.language(),
            encoding: encoding(ide),
            source: source.into(),
            query,
        })
    }

    pub(super) fn valid(&self, ide: &Ide, app: &App) -> bool {
        ide.active_editor(app) == Some(self.editor)
            && ide.active_path(app).as_ref() == Some(&self.path)
            && ide.project_root == self.root
            && encoding(ide) == self.encoding
            && app
                .get::<CodeEdit>(self.editor)
                .is_some_and(|e| e.version() == self.version && e.language() == self.language)
    }
}

fn encoding(ide: &Ide) -> crate::lsp::Encoding {
    ide.lsp
        .client
        .as_ref()
        .map_or(crate::lsp::Encoding::Utf16, |c| c.position_encoding())
}
