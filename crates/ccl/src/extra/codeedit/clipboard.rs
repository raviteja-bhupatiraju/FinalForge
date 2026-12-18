use super::*;

/// How copied editor text should be inserted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardKind {
    Selection,
    WholeLines,
}

/// An editor copy, retaining the semantics needed when pasting into another editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardPayload {
    pub text: String,
    pub kind: ClipboardKind,
}

impl CodeEdit {
    fn copy_payload(&self) -> ClipboardPayload {
        if self.sels().iter().all(|s| s.is_empty()) {
            let mut lines: Vec<usize> = self.sels().iter().map(|s| s.caret.line).collect();
            lines.dedup();
            let mut text = String::new();
            for line in lines {
                text.push_str(&self.line_text(line));
                text.push('\n');
            }
            ClipboardPayload {
                text,
                kind: ClipboardKind::WholeLines,
            }
        } else {
            let parts: Vec<String> = self
                .sels()
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| self.text_in(s.range()))
                .collect();
            ClipboardPayload {
                text: parts.join("\n"),
                kind: ClipboardKind::Selection,
            }
        }
    }

    pub fn copy(&mut self, app: &mut App) {
        let mut payload = self.copy_payload();
        self.line_clipboard = match payload.kind {
            ClipboardKind::WholeLines => Some(payload.text.clone()),
            ClipboardKind::Selection => None,
        };
        app.set_clipboard_text(&payload.text);
        crate::fire!(self.on_copy, app, self, &mut payload);
    }

    pub fn cut(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        let whole = self.sels().iter().all(|s| s.is_empty());
        self.copy(app);
        if whole {
            self.delete_lines(app);
        } else {
            self.delete_selection(app);
        }
    }

    pub fn paste(&mut self, app: &mut App) {
        let text = app.clipboard_text();
        let is_lines = self
            .line_clipboard
            .as_deref()
            .is_some_and(|l| normalize_newlines(l) == normalize_newlines(&text));
        let kind = if is_lines {
            ClipboardKind::WholeLines
        } else {
            ClipboardKind::Selection
        };
        self.paste_payload(app, &ClipboardPayload { text, kind });
    }

    /// Pastes a retained editor copy through native preparation, undo and formatting.
    /// Does not replace the system clipboard or emit a copy event.
    pub fn paste_payload(&mut self, app: &mut App, payload: &ClipboardPayload) {
        if payload.text.is_empty() || self.read_only {
            return;
        }
        macros::record_paste(self, payload);
        let text = self.prepared(&payload.text).into_owned();
        let single = self.sels().len() == 1;
        let whole = match payload.kind {
            ClipboardKind::WholeLines => self.sels().iter().all(|s| s.is_empty()),
            ClipboardKind::Selection => false,
        };
        let start = if whole {
            TextPos::new(self.caret().line, 0)
        } else {
            self.selection().start
        };
        let text = self.smart_pasted(text, whole);
        let offset = self.to_char(start);
        let before = self.version();
        self.paste_text(app, &text, whole);
        if single && self.version() != before {
            let mut range = TextRange::new(
                start,
                self.to_pos(offset.saturating_add(text.chars().count())),
            );
            if range.start < range.end {
                crate::fire!(self.on_paste, app, self, &mut range);
            }
        }
    }

    fn paste_text(&mut self, app: &mut App, text: &str, whole: bool) {
        self.dm().history.open = false;
        if whole {
            let n = isize::try_from(text.chars().count()).unwrap_or(isize::MAX);
            self.edit_selections(app, EditKind::Other, |me, s| {
                let ls = me.to_char(TextPos::new(s.caret.line, 0));
                let caret = n.saturating_add(isize::try_from(s.caret.col).unwrap_or(isize::MAX));
                (ls, ls, text.to_string(), caret, caret)
            });
            return;
        }
        let parts: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
        if self.sels().len() > 1 && parts.len() == self.sels().len() {
            let mut i = 0;
            self.edit_selections(app, EditKind::Other, |me, s| {
                let r = s.range();
                let t = parts[i].to_string();
                i += 1;
                let n = isize::try_from(t.chars().count()).unwrap_or(isize::MAX);
                (me.to_char(r.start), me.to_char(r.end), t, n, n)
            });
            return;
        }
        self.insert_text(app, text);
    }
}
