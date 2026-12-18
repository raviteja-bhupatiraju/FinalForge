//! Several tabs of one file: View > Split Editor opens the file in another editor group.
//!
//! Each tab has an editor control of its own, so the caret, the selection and the scrolling are
//! its own.  The text is shared by copying every change to the other tabs of the file as a small
//! edit (they keep their view), and the modified mark and a save belong to the file.  The first
//! tab is the file's tab for the language server and the features; the others are `view`s.

use super::*;
use ccl::extra::{CodeEdit, TextPos, TextRange};

/// The one edit that turns `old` into `new`: the range of `old` between their common beginning and
/// common end, and what replaces it.  `None` when they are equal.  Positions count characters.
pub fn minimal_edit(old: &str, new: &str) -> Option<(TextRange, String)> {
    if old == new {
        return None;
    }
    // Byte offsets on char boundaries; equal chars have equal byte lengths in both texts.
    let mut prefix = 0;
    for (a, b) in old.chars().zip(new.chars()) {
        if a != b {
            break;
        }
        prefix += a.len_utf8();
    }
    let mut suffix = 0;
    for (a, b) in old[prefix..].chars().rev().zip(new[prefix..].chars().rev()) {
        if a != b {
            break;
        }
        suffix += a.len_utf8();
    }
    let pos_of = |text: &str, at: usize| -> TextPos {
        let head = &text[..at];
        let line = head.bytes().filter(|b| *b == b'\n').count();
        let col = head.rsplit('\n').next().map_or(0, |l| l.chars().count());
        TextPos::new(line, col)
    };
    let range = TextRange::new(pos_of(old, prefix), pos_of(old, old.len() - suffix));
    Some((range, new[prefix..new.len() - suffix].to_string()))
}

impl Ide {
    /// View > Split Editor Right / Down: the file of tab `i` opens in a new group beside (under)
    /// the tab's group, as another tab of the same file.  With four groups already, in the next
    /// group.
    pub fn split_editor(&mut self, app: &mut App, i: usize, vertical: bool) {
        let Some(here) = self.doc_group(app, i) else {
            return;
        };
        let target = if self.group_count() < super::groups::MAX_GROUPS {
            self.split_group(app, here, vertical, false)
        } else {
            let order = self.groups_in_order();
            let at = order.iter().position(|g| *g == here).unwrap_or(0);
            Some(order[(at + 1) % order.len()])
        };
        let Some(target) = target else { return };
        if self.open_view(app, i, target).is_none() {
            self.remove_group_if_empty(app, target);
        }
    }

    /// Opens another tab of document `src`'s file in group `group` (its tab there, when it has
    /// one) and shows it.
    pub fn open_view(
        &mut self,
        app: &mut App,
        src: usize,
        group: Handle<PageControl>,
    ) -> Option<usize> {
        let path = self.docs[src].path.clone();
        if let Some(j) = self.doc_index_in_group(app, &path, group) {
            let page = self.docs[j].page.id();
            app.with_taken_as::<PageControl, _>(group, |app, pc| pc.select_page(app, Some(page)));
            app.set_focus(self.docs[j].editor.id());
            return Some(j);
        }
        let (text, modified, format, indent, caret) = {
            let e = &app[self.docs[src].editor];
            (
                e.text(),
                e.modified(),
                self.docs[src].format,
                self.docs[src].indent,
                e.caret(),
            )
        };
        let (page, editor) = self.make_editor_tab(app, &path, group);
        self.apply_editor_options_to(app, editor.id());
        self.apply_indent_to(app, editor.id(), indent);
        app[editor].set_text(&text);
        app[editor].set_modified(modified);
        app[editor].set_caret(caret, false);
        let stamp = self.docs[src].stamp;
        self.docs.push(OpenDoc {
            path: path.clone(),
            page,
            editor,
            format,
            indent,
            oddity: None,
            lossy: self.docs[src].lossy,
            mixed_eol: self.docs[src].mixed_eol,
            stamp,
            shown_modified: modified,
            disk_bar: None,
            deleted: self.docs[src].deleted,
            clean_when_deleted: false,
            pinned: false,
            preview: false,
            shown_caption: String::new(),
            view: true,
            ec: self.docs[src].ec.clone(),
        });
        let j = self.docs.len() - 1;
        if self.docs[src].disk_bar.is_some() {
            self.show_tab_disk_bar(app, j, self.docs[src].deleted);
        }
        self.ec_reapply_ruler(app, editor.id());
        self.doc_opened(app, j);
        self.features_doc_opened(app, j);
        self.refresh_doc_caption(app, j);
        app.with_taken_as::<PageControl, _>(group, |app, pc| pc.select_page(app, Some(page.id())));
        app.set_focus(editor.id());
        self.editor_page_changed(app);
        Some(j)
    }

    /// An editor changed: the other tabs of its file take the new text as one small edit.
    pub fn sync_views(&mut self, app: &mut App, editor: ComponentId) {
        let Some(from) = self.docs.iter().position(|d| d.editor.id() == editor) else {
            return;
        };
        let others: Vec<usize> = self
            .doc_tabs_of(&self.docs[from].path)
            .into_iter()
            .filter(|j| *j != from)
            .collect();
        if others.is_empty() {
            return;
        }
        let (text, modified) = (
            app[self.docs[from].editor].text(),
            app[self.docs[from].editor].modified(),
        );
        for j in others {
            let target = self.docs[j].editor;
            let current = app[target].text();
            if let Some(edit) = minimal_edit(&current, &text) {
                app.with_taken_as::<CodeEdit, _>(target, |app, e| e.apply_edits(app, &[edit]));
            }
            if app[target].modified() != modified {
                app[target].set_modified(modified);
            }
            let source = self.docs[from].editor;
            app.with_taken_as::<CodeEdit, _>(target, |app, e| {
                e.sync_tracked_decorations(&app[source]);
            });
            self.update_doc_caption(app, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies the edit to `old` the way an editor would (positions in characters).
    fn apply(old: &str, edit: &(TextRange, String)) -> String {
        let chars: Vec<char> = old.chars().collect();
        let at = |p: TextPos| -> usize {
            let mut line = 0;
            let mut i = 0;
            while line < p.line {
                i += chars[i..].iter().position(|c| *c == '\n').expect("line") + 1;
                line += 1;
            }
            i + p.col
        };
        let (a, b) = (at(edit.0.start), at(edit.0.end));
        let mut out: String = chars[..a].iter().collect();
        out.push_str(&edit.1);
        out.extend(&chars[b..]);
        out
    }

    #[test]
    fn equal_texts_need_no_edit() {
        assert!(minimal_edit("a\nb", "a\nb").is_none());
        assert!(minimal_edit("", "").is_none());
    }

    #[test]
    fn the_edit_is_the_part_that_differs() {
        let (r, t) = minimal_edit("fn a() {}\nfn b() {}\n", "fn a() {}\nfn bb() {}\n").unwrap();
        assert_eq!(
            (r.start, r.end, t.as_str()),
            (TextPos::new(1, 4), TextPos::new(1, 4), "b")
        );
        // A deletion across lines.
        let (r, t) = minimal_edit("one\ntwo\nthree", "one\nthree").unwrap();
        assert_eq!(t, "");
        assert_eq!(apply("one\ntwo\nthree", &(r, t)), "one\nthree");
    }

    #[test]
    fn any_two_texts_are_joined_by_their_edit() {
        let samples = [
            "",
            "a",
            "ab",
            "a\nb",
            "aXb",
            "fn main() {\n    println!(\"hi\");\n}\n",
            "fn main() {\n}\n",
            "ünï\ncödé\n",
            "aaa",
            "aa",
            "aaaa",
            "x\n\ny\n",
        ];
        for a in samples {
            for b in samples {
                match minimal_edit(a, b) {
                    None => assert_eq!(a, b),
                    Some(e) => assert_eq!(apply(a, &e), b, "{a:?} -> {b:?}"),
                }
            }
        }
    }
}
