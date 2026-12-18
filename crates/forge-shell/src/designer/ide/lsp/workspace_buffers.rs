use super::*;
use crate::refactor::plan::{FileSnapshot, Source};
use crate::refactor::textpos::CharEdit;
use crate::refactor::txn::Buffers;

/// Open editors first, the disk for files not open; edits go to editors
/// (files not open are opened), one undo step each.
pub struct IdeBuffers<'a> {
    pub ide: &'a mut Ide,
    pub app: &'a mut App,
}

impl Source for IdeBuffers<'_> {
    fn text(&self, path: &Path) -> Option<String> {
        match self.ide.doc_index(path) {
            Some(i) => Some(self.app[self.ide.docs[i].editor].text()),
            None => super::super::code::read_text(path).ok().map(|(t, _)| t),
        }
    }
    fn snapshot(&self, path: &Path) -> Option<FileSnapshot> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        let index = self.ide.doc_index(path);
        let decoded = match index {
            Some(i) => bytes
                .as_deref()
                .map(|bytes| self.ide.decode_doc_bytes(i, bytes)),
            None => bytes.as_deref().map(crate::designer::textfile::decode),
        };
        let (text, mut format) = match index {
            Some(i) => (
                self.app[self.ide.docs[i].editor].text(),
                self.ide.docs[i].format,
            ),
            None => {
                let decoded = decoded.as_ref()?;
                (decoded.text.clone(), decoded.format)
            }
        };
        let bytes = if let Some(decoded) = decoded.as_ref().filter(|d| d.text == text) {
            format = decoded.format;
            bytes
        } else {
            None
        };
        Some(FileSnapshot {
            text,
            format,
            bytes,
            permissions: std::fs::metadata(path).ok().map(|m| m.permissions()),
        })
    }
    fn version(&self, path: &Path) -> Option<i32> {
        // The client of the file's own session (a Python file in a Rust project).
        let session = match self.ide.other_session(path) {
            Some(l) => self
                .ide
                .parked_index(path, l.id())
                .map(|i| &self.ide.lsp_parked[i])?,
            None => &self.ide.lsp,
        };
        session.client.as_ref().and_then(|c| c.version(path))
    }
    fn exists(&self, path: &Path) -> bool {
        self.ide.doc_index(path).is_some() || path.exists()
    }
}

impl IdeBuffers<'_> {
    fn editor(&mut self, path: &Path) -> Result<Handle<CodeEdit>, String> {
        if self.ide.doc_index(path).is_none() && !self.ide.open_file(self.app, path, None) {
            return Err(format!("could not open {}", path.display()));
        }
        let i = self
            .ide
            .doc_index(path)
            .ok_or_else(|| format!("{} is not open", path.display()))?;
        Ok(self.ide.docs[i].editor)
    }
    fn resource(&mut self, op: lt::ResourceOp, what: &str) -> Result<(), String> {
        if self.ide.resource_op(self.app, &op) {
            Ok(())
        } else {
            Err(format!("could not {what}"))
        }
    }
}

impl Buffers for IdeBuffers<'_> {
    fn write(&mut self, path: &Path, edits: &[CharEdit], _new: &str) -> Result<(), String> {
        let editor = self.editor(path)?;
        if self.app[editor].read_only() {
            return Err(format!("{} is read-only", path.display()));
        }
        let ranges: Vec<(TextRange, String)> = edits
            .iter()
            .map(|e| {
                (
                    TextRange::new(
                        TextPos::new(e.start.0 as usize, e.start.1 as usize),
                        TextPos::new(e.end.0 as usize, e.end.1 as usize),
                    ),
                    e.text.clone(),
                )
            })
            .collect();
        let ok = self
            .app
            .with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.apply_edits(app, &ranges))
            .unwrap_or(false);
        if ok {
            Ok(())
        } else {
            Err(format!(
                "the editor refused the edits in {}",
                path.display()
            ))
        }
    }
    fn unwrite(&mut self, path: &Path, old: &str) -> Result<(), String> {
        let editor = self.editor(path)?;
        let norm = |s: &str| crate::refactor::textpos::normalize_eol(s, "\n");
        if norm(&self.app[editor].text()) == norm(old) {
            return Ok(());
        }
        let now = self.app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            ed.undo(app);
            ed.text()
        });
        match now {
            Some(t) if norm(&t) == norm(old) => Ok(()),
            _ => Err(format!("undo did not restore {}", path.display())),
        }
    }
    fn create(&mut self, path: &Path) -> Result<(), String> {
        self.resource(
            lt::ResourceOp::Create(lt::CreateFile {
                uri: crate::lsp::path_to_uri(path),
                options: Some(lt::CreateFileOptions {
                    overwrite: Some(true),
                    ignore_if_exists: Some(false),
                }),
                annotation_id: None,
            }),
            &format!("create {}", path.display()),
        )
    }
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.resource(
            lt::ResourceOp::Rename(lt::RenameFile {
                old_uri: crate::lsp::path_to_uri(from),
                new_uri: crate::lsp::path_to_uri(to),
                options: Some(lt::RenameFileOptions {
                    overwrite: Some(true),
                    ignore_if_exists: Some(false),
                }),
                annotation_id: None,
            }),
            &format!("rename {}", from.display()),
        )
    }
    fn put(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        ccl::fsutil::write_atomic(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        // An open editor must not go stale: it takes the written text as one undoable edit.
        if self.ide.doc_index(path).is_some() {
            self.ide.reload_doc(self.app, path);
        }
        Ok(())
    }
    fn restore(&mut self, path: &Path, snapshot: &FileSnapshot) -> Result<(), String> {
        let encoded;
        let bytes = match &snapshot.bytes {
            Some(bytes) => bytes.as_slice(),
            None => {
                encoded = crate::designer::textfile::encode(&snapshot.text, &snapshot.format);
                encoded.as_slice()
            }
        };
        ccl::fsutil::write_atomic(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some(permissions) = &snapshot.permissions {
            std::fs::set_permissions(path, permissions.clone())
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        if self.ide.doc_index(path).is_some() {
            self.ide.reload_doc(self.app, path);
        }
        Ok(())
    }
    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.resource(
            lt::ResourceOp::Delete(lt::DeleteFile {
                uri: crate::lsp::path_to_uri(path),
                options: None,
            }),
            &format!("delete {}", path.display()),
        )
    }
}

#[cfg(test)]
#[path = "resource_tests.rs"]
mod resource_tests;
