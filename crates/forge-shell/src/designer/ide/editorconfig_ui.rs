//! EditorConfig in the IDE: the `.editorconfig` files that govern an open file
//! ([`crate::editorconfig`]) set its indentation, line ends, encoding, the tidying on
//! save and the ruler, when the file opens and again when one of those files changes (checked
//! while the tab is in front, and at once when an `.editorconfig` is saved here).
//!
//! Precedence: EditorConfig overrides the IDE's defaults (the detected indentation, the
//! tab width of Tools > Options, the tidying of Files) but not what the user chose for this
//! file in this session (the status bar's indentation, line end and encoding).  The setting
//! `editor.editorconfig` (Tools > Options > Editor) turns the whole thing off.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::code::replace_text_undoably;
use super::features::files::ST_EC;
use super::*;
use crate::designer::textfile::{self, Decoded, Eol, Indent, TextFormat};
use crate::editorconfig::{self, Charset, EndOfLine, IndentStyle, MaxLineLength, Resolved};
use ccl::extra::CodeEdit;

/// The feature setting: `false` turns EditorConfig off.
pub const SET_ENABLED: &str = "editor.editorconfig";

/// What one open file knows about EditorConfig.
#[derive(Clone, Default)]
pub struct DocEc {
    /// The properties that apply now (`None`: EditorConfig is off for the file).
    pub active: Option<Resolved>,
    /// When each `.editorconfig` that was looked at changed last (`None`: it was not there).
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
    /// The indentation and format before EditorConfig had a say.
    base: Option<(Option<Indent>, TextFormat)>,
    /// The user chose the indentation, the line end or the encoding of this file: those stay.
    pub user_indent: bool,
    pub user_eol: bool,
    pub user_charset: bool,
    /// The ruler comes from `max_line_length`.
    ruler: bool,
}

impl DocEc {
    /// The file was read again: its format is the base the properties apply to.
    pub fn rebase_format(&mut self, format: TextFormat) {
        if let Some(b) = &mut self.base {
            b.1 = format;
        }
    }
}

/// The indentation of a file: what the properties say on top of `base`.
pub fn merge_indent(base: Option<Indent>, r: &Resolved, default_width: usize) -> Option<Indent> {
    let style = r.indent_style;
    let cols = r.indent_columns();
    if style.is_none() && cols.is_none() && r.tab_width.is_none() {
        return base;
    }
    let tabs = style.map_or(base.is_some_and(|b| b.tabs), |s| s == IndentStyle::Tab);
    let base_size = base.map(|b| b.size).filter(|s| *s > 0);
    let size = if tabs {
        // The tab's width; 0: the editor's own.
        r.tab_width.or(cols).or(base_size).unwrap_or(0)
    } else {
        cols.or(base_size).unwrap_or(default_width)
    };
    Some(Indent { tabs, size })
}

/// The line end an `end_of_line` value names.
pub fn eol_of(e: EndOfLine) -> Eol {
    match e {
        EndOfLine::Lf => Eol::Lf,
        EndOfLine::Cr => Eol::Cr,
        EndOfLine::CrLf => Eol::CrLf,
    }
}

/// The encoding and byte order mark a `charset` value names.
pub fn format_of(c: Charset) -> (&'static encoding_rs::Encoding, bool) {
    match c {
        Charset::Utf8 => (encoding_rs::UTF_8, false),
        Charset::Utf8Bom => (encoding_rs::UTF_8, true),
        // Latin-1 as the web (and so `encoding_rs`) has it.
        Charset::Latin1 => (encoding_rs::WINDOWS_1252, false),
        Charset::Utf16Be => (encoding_rs::UTF_16BE, true),
        Charset::Utf16Le => (encoding_rs::UTF_16LE, true),
    }
}

/// A file read as its `charset` says when it has no byte order mark that says otherwise.
pub fn decode_with_charset(bytes: &[u8], d: Decoded, charset: Option<Charset>) -> Decoded {
    let has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF])
        || bytes.starts_with(&[0xFF, 0xFE])
        || bytes.starts_with(&[0xFE, 0xFF]);
    match charset {
        Some(c @ (Charset::Latin1 | Charset::Utf16Be | Charset::Utf16Le)) if !has_bom => {
            textfile::decode_as(bytes, format_of(c).0)
        }
        _ => d,
    }
}

/// `text` tidied for saving: see [`editorconfig::tidy`]; `trim_final` also removes the extra
/// line breaks after the last one.
pub fn tidy_for_save(
    text: &str,
    trim: bool,
    final_newline: Option<bool>,
    trim_final: bool,
) -> String {
    let mut out = editorconfig::tidy(text, trim, final_newline);
    if trim_final && final_newline != Some(false) {
        let kept = out.trim_end_matches('\n').len();
        if out.len() - kept > 1 {
            out.truncate(kept + 1);
        }
    }
    out
}

fn stamps_of(paths: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>)> {
    paths
        .iter()
        .map(|p| (p.clone(), super::code::stamp_of(p)))
        .collect()
}

impl Ide {
    /// Whether `.editorconfig` files are honored (the default).
    pub fn ec_enabled(&self) -> bool {
        self.feature_setting(SET_ENABLED) != Some("false")
    }

    /// Reads a text file the way EditorConfig's `charset` says (else as any text file).
    pub fn ec_read(&self, path: &Path) -> std::io::Result<Decoded> {
        let bytes = std::fs::read(path)?;
        let d = textfile::decode(&bytes);
        if !self.ec_enabled() {
            return Ok(d);
        }
        let charset = editorconfig::resolve(path).charset;
        Ok(decode_with_charset(&bytes, d, charset))
    }

    /// Reads document `i`'s file as the document is decoded: in the encoding the user chose for it
    /// (Reopen with Encoding) when there is one, else as `ec_read` does (SHELL-20).
    pub fn read_as_doc(&self, i: usize) -> std::io::Result<Decoded> {
        let bytes = std::fs::read(&self.docs[i].path)?;
        Ok(self.decode_doc_bytes(i, &bytes))
    }

    pub(super) fn decode_doc_bytes(&self, i: usize, bytes: &[u8]) -> Decoded {
        let doc = &self.docs[i];
        if doc.ec.user_charset {
            return textfile::decode_as(bytes, doc.format.encoding);
        }
        let decoded = textfile::decode(bytes);
        let charset = self
            .ec_enabled()
            .then(|| editorconfig::resolve(&doc.path).charset)
            .flatten();
        decode_with_charset(bytes, decoded, charset)
    }

    /// Resolves and applies the properties for document `i` (when it opens, when an
    /// `.editorconfig` changed, when the setting changed).
    pub fn ec_apply_doc(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        let resolved = if self.ec_enabled() && !super::rfm_edit::is_rfm(&path) {
            Some(editorconfig::resolve(&path))
        } else {
            None
        };
        let stamps = resolved
            .as_ref()
            .map(|r| stamps_of(&r.visited))
            .unwrap_or_default();
        let r = resolved.clone().unwrap_or_default();
        let default_width = self.settings.editor.tab_width;
        let editor = self.docs[i].editor;
        let mut apply_indent = false;
        {
            let doc = &mut self.docs[i];
            let (base_indent, base_format) = *doc.ec.base.get_or_insert((doc.indent, doc.format));
            if !doc.ec.user_indent {
                let merged = merge_indent(base_indent, &r, default_width);
                apply_indent = merged != doc.indent || r.indent_style.is_some();
                doc.indent = merged;
            }
            if !doc.ec.user_eol {
                doc.format.eol = r.end_of_line.map_or(base_format.eol, eol_of);
            }
        }
        if !self.docs[i].ec.user_charset {
            let target = match r.charset {
                Some(c) => format_of(c),
                None => {
                    let b = self.docs[i].ec.base.map(|b| b.1).unwrap_or_default();
                    (b.encoding, b.bom)
                }
            };
            let cur = self.docs[i].format;
            if (cur.encoding, cur.bom) != target {
                // Only when every character survives the new encoding.
                let text = app[editor].text();
                let probe = TextFormat {
                    encoding: target.0,
                    bom: target.1,
                    eol: Eol::Lf,
                };
                let back = textfile::decode_as(&textfile::encode(&text, &probe), target.0);
                if back.text == text {
                    self.docs[i].format.encoding = target.0;
                    self.docs[i].format.bom = target.1;
                } else {
                    self.set_status(
                        app,
                        format!(
                            "{}: .editorconfig asks for {} but some characters do not fit; the encoding stays.",
                            self.docs[i].name(),
                            r.charset.map_or("", Charset::name)
                        ),
                    );
                }
            }
        }
        if apply_indent {
            let indent = self.docs[i].indent;
            self.apply_indent_to(app, editor.id(), indent);
        }
        self.share_doc_state(i);
        // The ruler.
        let ruler = match r.max_line_length {
            Some(MaxLineLength::Columns(n)) => Some(vec![n]),
            Some(MaxLineLength::Off) => Some(Vec::new()),
            None => None,
        };
        let had_ruler = self.docs[i].ec.ruler;
        match ruler {
            Some(cols) => app[editor].set_rulers(cols),
            None if had_ruler => {
                let cols = self.settings_rulers();
                app[editor].set_rulers(cols);
            }
            None => {}
        }
        let doc = &mut self.docs[i];
        doc.ec.ruler = r.max_line_length.is_some();
        doc.ec.active = resolved;
        doc.ec.stamps = stamps;
        self.ec_update_status(app);
    }

    /// The ruler columns of the editor options (`editor.rulers`).
    fn settings_rulers(&self) -> Vec<usize> {
        self.feature_setting("editor.rulers")
            .unwrap_or_default()
            .split([',', ' '])
            .filter_map(|c| c.trim().parse().ok())
            .collect()
    }

    /// The editors of documents with a ruler from EditorConfig keep it after the options reapplied theirs.
    pub fn ec_reapply_ruler(&self, app: &mut App, editor: ComponentId) {
        let Some(d) = self.docs.iter().find(|d| d.editor.id() == editor) else {
            return;
        };
        let Some(r) = d.ec.active.as_ref() else {
            return;
        };
        let cols = match r.max_line_length {
            Some(MaxLineLength::Columns(n)) => vec![n],
            Some(MaxLineLength::Off) => Vec::new(),
            None => return,
        };
        if let Some(e) = app.get_mut::<CodeEdit>(editor) {
            e.set_rulers(cols);
        }
    }

    /// Applies the properties again when an `.editorconfig` that matters changed, appeared or
    /// went since they were read.
    pub fn ec_recheck(&mut self, app: &mut App, i: usize) {
        let stale = match &self.docs[i].ec.active {
            Some(_) => self.docs[i]
                .ec
                .stamps
                .iter()
                .any(|(p, t)| super::code::stamp_of(p) != *t),
            None => self.ec_enabled(),
        };
        if stale {
            self.ec_apply_doc(app, i);
        }
    }

    /// Every open file again (the setting changed, or an `.editorconfig` was saved here).
    pub fn ec_apply_all(&mut self, app: &mut App) {
        for i in 0..self.docs.len() {
            self.ec_apply_doc(app, i);
        }
    }

    /// The status bar's EditorConfig panel for the file in front.
    pub fn ec_update_status(&mut self, app: &mut App) {
        let active = self
            .active_doc(app)
            .and_then(|i| self.docs[i].ec.active.clone())
            .filter(|r| !r.is_empty());
        let (text, tip) = match &active {
            Some(r) => (
                "EditorConfig".to_string(),
                format!(
                    "{}. Click to open {}.",
                    r.describe(),
                    r.sources
                        .first()
                        .map_or_else(String::new, |p| p.display().to_string())
                ),
            ),
            None => (String::new(), String::new()),
        };
        self.set_status_item(app, ST_EC, text);
        if let (Some(s), Some(i)) = (self.status, self.status_item_index(ST_EC)) {
            app[s].set_panel_tip(i, tip);
        }
    }

    /// Opens the `.editorconfig` that governs the file in front (the nearest one that sets something).
    pub fn ec_open_governing(&mut self, app: &mut App) {
        let source = self
            .active_doc(app)
            .and_then(|i| self.docs[i].ec.active.as_ref())
            .and_then(|r| r.sources.first().cloned());
        match source {
            Some(p) => {
                self.open_file(app, &p, None);
            }
            None => self.set_status(app, "No .editorconfig applies to this file.".to_string()),
        }
    }

    /// Tidies document `i` for saving as EditorConfig and Files ask: one undoable edit.
    /// `trim`, `insert` and `trim_final` are the IDE's own settings; the properties win.
    pub fn ec_tidy(&mut self, app: &mut App, i: usize, trim: bool, insert: bool, trim_final: bool) {
        let (ec_trim, ec_final) = self.docs[i].ec.active.as_ref().map_or((None, None), |r| {
            (r.trim_trailing_whitespace, r.insert_final_newline)
        });
        let trim = ec_trim.unwrap_or(trim);
        let final_newline = ec_final.or(insert.then_some(true));
        let editor = self.docs[i].editor;
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            if ed.read_only() {
                return;
            }
            let text = ed.text();
            // Binary content is not text to tidy.
            if text.contains('\0') {
                return;
            }
            let new = tidy_for_save(&text, trim, final_newline, trim_final);
            if new != text {
                replace_text_undoably(ed, app, &new);
            }
        });
    }

    /// Whether the properties of document `i` say anything about the tidying on save.
    pub fn ec_tidies(&self, i: usize) -> bool {
        self.docs[i].ec.active.as_ref().is_some_and(|r| {
            r.trim_trailing_whitespace.is_some() || r.insert_final_newline.is_some()
        })
    }

    /// The user chose this file's indentation, line end or encoding: EditorConfig leaves it.
    pub fn ec_user_chose(&mut self, i: usize, indent: bool, eol: bool, charset: bool) {
        let ec = &mut self.docs[i].ec;
        ec.user_indent |= indent;
        ec.user_eol |= eol;
        ec.user_charset |= charset;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editorconfig::resolve_with;
    use std::collections::HashMap;

    fn resolved(body: &str) -> Resolved {
        let mut m: HashMap<PathBuf, Vec<u8>> = HashMap::new();
        m.insert(
            PathBuf::from("/p/.editorconfig"),
            format!("root = true\n[*]\n{body}").into_bytes(),
        );
        resolve_with(Path::new("/p/x.rs"), &|p| m.get(p).cloned())
    }

    #[test]
    fn indent_merges_over_the_base() {
        let base = Some(Indent {
            tabs: false,
            size: 2,
        });
        // Nothing about indentation: the base stays.
        assert_eq!(merge_indent(base, &resolved("end_of_line = lf\n"), 4), base);
        // A size alone keeps the base's style.
        assert_eq!(
            merge_indent(base, &resolved("indent_size = 8\n"), 4),
            Some(Indent {
                tabs: false,
                size: 8
            })
        );
        // Tabs, width from tab_width.
        assert_eq!(
            merge_indent(base, &resolved("indent_style = tab\ntab_width = 6\n"), 4),
            Some(Indent {
                tabs: true,
                size: 6
            })
        );
        // Tabs and nothing else: the editor's own width (0).
        assert_eq!(
            merge_indent(None, &resolved("indent_style = tab\n"), 4),
            Some(Indent {
                tabs: true,
                size: 0
            })
        );
        // Spaces without a size: the base's, else the option's.
        assert_eq!(
            merge_indent(None, &resolved("indent_style = space\n"), 4),
            Some(Indent {
                tabs: false,
                size: 4
            })
        );
        assert_eq!(
            merge_indent(base, &resolved("indent_style = space\n"), 4),
            Some(Indent {
                tabs: false,
                size: 2
            })
        );
    }

    #[test]
    fn charsets_decode_and_name_their_format() {
        let latin = [0x63, 0x61, 0x66, 0xE9]; // "café" in Latin-1
        let d = textfile::decode(&latin);
        assert!(d.guessed);
        let d = decode_with_charset(&latin, d, Some(Charset::Latin1));
        assert_eq!(d.text, "café");
        assert!(!d.guessed && !d.lossy);
        // Valid UTF-8 declared latin1 is read as latin1 (the declaration rules).
        let utf8 = "é".as_bytes();
        let d = decode_with_charset(utf8, textfile::decode(utf8), Some(Charset::Latin1));
        assert_eq!(d.text.chars().count(), 2);
        // A byte order mark rules over the declaration.
        let bom = [0xEF, 0xBB, 0xBF, b'a'];
        let d = decode_with_charset(&bom, textfile::decode(&bom), Some(Charset::Latin1));
        assert_eq!(d.text, "a");
        assert!(d.format.bom);
        // UTF-16 without a mark.
        let le = [b'h', 0, b'i', 0];
        let d = decode_with_charset(&le, textfile::decode(&le), Some(Charset::Utf16Le));
        assert_eq!(d.text, "hi");
        assert_eq!(format_of(Charset::Utf8Bom), (encoding_rs::UTF_8, true));
        assert_eq!(eol_of(EndOfLine::CrLf), Eol::CrLf);
    }

    #[test]
    fn tidying_for_save() {
        assert_eq!(
            tidy_for_save("a  \nb\n\n\n", true, Some(true), true),
            "a\nb\n"
        );
        assert_eq!(
            tidy_for_save("a  \nb\n\n\n", true, Some(true), false),
            "a\nb\n\n\n"
        );
        assert_eq!(tidy_for_save("a\n\n", false, Some(false), true), "a");
        assert_eq!(tidy_for_save("a", false, None, false), "a");
    }
}
