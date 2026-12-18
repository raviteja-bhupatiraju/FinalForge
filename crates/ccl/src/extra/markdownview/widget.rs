//! The component face of [`MarkdownView`]: the properties, methods and
//! events a form designer, an `.rfm` and the language bindings see.
//!
//! A host (the assistant transcript) hands the view a list of documents;
//! a form holds a single document, set as `Markdown` (one string) or
//! `Lines` (a string list, as the inspector edits it), from a file with
//! `LoadFromFile`, or streamed in with `AppendMarkdown`.

use std::path::Path;

use crate::app::App;

use super::link::LinkKind;
use super::model::MdDoc;
use super::view::*;

impl MarkdownView {
    /// The whole document's Markdown source.
    pub fn markdown(&self) -> String {
        self.markdown_source()
    }

    /// Replaces the content with one document (the view shows its start).
    /// Usable without an `App` (a property setter): the scroll bar is
    /// recomputed at the next paint.
    pub fn set_markdown(&mut self, text: &str) {
        if let [only] = self.items.as_slice()
            && !only.is_row()
        {
            if only.text() == text {
                return;
            }
            let doc = only.clone();
            doc.set_text(text);
        } else if text.is_empty() {
            self.items.clear();
        } else {
            self.items = vec![MdDoc::new(text)];
        }
        if text.is_empty() {
            self.items.clear();
        }
        self.anchor = None;
        self.caret = None;
        self.focus = None;
        self.hscroll.borrow_mut().clear();
        self.follow.set(false);
        self.top.set(0);
        self.stale.set(true);
        self.ctl.invalidate();
    }

    /// [`set_markdown`](Self::set_markdown) with the scroll bar updated now.
    pub fn set_markdown_in(&mut self, app: &mut App, text: &str) {
        self.set_markdown(text);
        self.sync(app);
    }

    /// Adds to the end of the document (a streamed reply) and keeps the
    /// scroll position unless the view was at the end.
    pub fn append_markdown(&mut self, app: &mut App, text: &str) {
        let mut all = self.markdown_source();
        all.push_str(text);
        let (top, follow) = (self.top.get(), self.follow.get());
        if self.items.len() == 1 && !self.items[0].is_row() {
            self.items[0].set_text(&all);
            self.stale.set(true);
        } else {
            self.set_markdown(&all);
        }
        self.top.set(top);
        self.follow.set(follow);
        self.sync(app);
    }

    /// `LoadFromFile`: reads a Markdown file (UTF-8), and sets `BasePath`
    /// to its folder when none was set.
    pub fn load_from_file(&mut self, app: &mut App, path: &Path) -> std::io::Result<()> {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        if self.base_path.is_empty()
            && let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
        {
            self.base_path = dir.to_string_lossy().into_owned();
        }
        self.set_markdown_in(app, text);
        Ok(())
    }

    /// `SaveToFile`: the Markdown source.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.markdown_source())
    }

    /// The source as lines (the `Lines` property).
    pub fn lines(&self) -> Vec<String> {
        let s = self.markdown_source();
        if s.is_empty() {
            Vec::new()
        } else {
            s.lines().map(str::to_string).collect()
        }
    }

    /// Sets the source from lines.
    pub fn set_lines(&mut self, lines: &[String]) {
        self.set_markdown(&lines.join("\n"));
    }

    /// `BasePath`: the folder relative file links are resolved against.
    pub fn base_path(&self) -> &str {
        &self.base_path
    }

    pub fn set_base_path(&mut self, p: &str) {
        self.base_path = p.to_string();
    }

    /// A link's file path made absolute with `BasePath` (a path that is
    /// absolute, or no `BasePath`: as it is).
    pub fn resolve_path(&self, path: &str) -> String {
        let p = Path::new(path);
        if p.is_absolute() || self.base_path.is_empty() {
            path.to_string()
        } else {
            Path::new(&self.base_path)
                .join(p)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// Whether the view has any content.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The selection as plain text.
    pub fn selection_text(&self, app: &App) -> String {
        self.selected_text(app)
    }

    /// The part after `#` of the last-hovered or clicked anchor link, scrolled to
    /// the heading with that slug.  Returns whether a heading was found.
    pub fn scroll_to_anchor(&mut self, app: &App, anchor: &str) -> bool {
        let want = slug(anchor.trim_start_matches('#'));
        if want.is_empty() {
            return false;
        }
        let n = self.items.len();
        for item in 0..n {
            let doc = self.items[item].clone();
            for b in 0..doc.block_count() {
                let src = doc.source(b);
                let first = src.lines().next().unwrap_or("");
                if first.starts_with('#') && slug(first.trim_start_matches('#')) == want {
                    self.scroll_to_block(app, item, b);
                    return true;
                }
            }
        }
        false
    }
}

/// A heading's anchor: lowercase, spaces as dashes, punctuation dropped.
fn slug(h: &str) -> String {
    let mut out = String::new();
    for c in h.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if c == ' ' || c == '-' {
            out.push('-');
        }
    }
    out
}

impl LinkArgs {
    /// The kind of link as a word: `web`, `file`, `anchor` or `blocked`.
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            LinkKind::Web => "web",
            LinkKind::File { .. } => "file",
            LinkKind::Anchor => "anchor",
            LinkKind::Blocked => "blocked",
        }
    }
    /// The file path of a file link (empty otherwise).
    pub fn file_path(&self) -> String {
        match &self.kind {
            LinkKind::File { path, .. } => path.clone(),
            _ => String::new(),
        }
    }
    /// The 1-based line of a `path:line` link (0: none).
    pub fn file_line(&self) -> i64 {
        match &self.kind {
            LinkKind::File { line: Some(l), .. } => *l as i64,
            _ => 0,
        }
    }
}

crate::reflect_args! {
    "MarkdownLinkArgs" => LinkArgs {
        url: Str (url);
        kind: Str { get(a) a.kind_name().to_string(); }
        file_path: Str { get(a) a.file_path(); }
        line: Int { get(a) a.file_line(); }
        item: Int (item);
    }
    "MarkdownHoverArgs" => HoverArgs {
        url: Str (url);
    }
}

crate::reflect_methods! {
    impl MarkdownView : crate::methods::CONTROL {
        /// The Markdown source.
        fn Markdown(s, app) -> Str { s.markdown() }
        /// Replaces the document.
        fn SetMarkdown(s, app, text: Str) { s.set_markdown_in(app, &text) }
        /// Adds to the end of the document (a streamed reply).
        fn AppendMarkdown(s, app, text: Str) { s.append_markdown(app, &text) }
        fn Clear(s, app) { s.set_markdown_in(app, "") }
        /// Reads a Markdown file; `BasePath` becomes its folder when empty.
        fn LoadFromFile(s, app, path: Str) -> Bool { s.load_from_file(app, Path::new(&path)).map(|_| true).map_err(|e| crate::methods::fail(e.to_string()))? }
        fn SaveToFile(s, app, path: Str) -> Bool { s.save_to_file(Path::new(&path)).map(|_| true).map_err(|e| crate::methods::fail(e.to_string()))? }
        /// The text as shown (no markup).
        fn PlainText(s, app) -> Str { s.plain_text(app) }
        fn SelectedText(s, app) -> Str { s.selected_text(app) }
        fn HasSelection(s, app) -> Bool { s.has_selection() }
        fn SelectAll(s, app) { s.select_all(app) }
        fn ClearSelection(s, app) { s.clear_selection() }
        /// Copies the selection as plain text (`False`: nothing selected).
        fn CopyToClipboard(s, app) -> Bool { s.copy(app, false) }
        /// Copies the selection as Markdown source.
        fn CopyMarkdownToClipboard(s, app) -> Bool { s.copy(app, true) }
        fn ScrollToTop(s, app) { s.scroll_to_top() }
        fn ScrollToEnd(s, app) { s.scroll_to_end() }
        fn ScrollBy(s, app, dy: Int) { s.scroll_by(dy as i32) }
        /// Scrolls to the heading an `#anchor` link names (`False`: none).
        fn ScrollToAnchor(s, app, anchor: Str) -> Bool { s.scroll_to_anchor(app, &anchor) }
        /// A link's file path made absolute with `BasePath`.
        fn ResolvePath(s, app, path: Str) -> Str { s.resolve_path(&path) }
    }
}

pub(super) fn register_arg_types() {
    crate::event::register_args_type::<LinkArgs>("ccl::extra::markdownview::LinkArgs");
    crate::event::register_args_type::<HoverArgs>("ccl::extra::markdownview::HoverArgs");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reflect::{Reflect, Value};

    #[test]
    fn it_is_a_component_with_text_events_and_methods() {
        let app = App::headless();
        assert!(app.classes.contains("MarkdownView"));
        let mut c = app.classes.construct("MarkdownView").unwrap();
        let props: Vec<&str> = c.prop_list().iter().map(|p| p.name).collect();
        for n in [
            "Lines",
            "Markdown",
            "BasePath",
            "WrapCode",
            "OnLinkClick",
            "OnHoverLink",
            "OnSelectionChange",
        ] {
            assert!(props.contains(&n), "{n} in {props:?}");
        }
        assert_eq!(
            crate::event::args_type_of(&mut *c, "OnLinkClick"),
            Some("ccl::extra::markdownview::LinkArgs")
        );
        assert_eq!(
            crate::event::args_type_of(&mut *c, "OnHoverLink"),
            Some("ccl::extra::markdownview::HoverArgs")
        );
    }

    #[test]
    fn markdown_loads_from_an_rfm_and_from_code() {
        let mut app = App::headless();
        let rfm = "object Form1: Form\n  Width = 400\n  Height = 300\n  object Doc: MarkdownView\n    Width = 380\n    Height = 200\n    BasePath = 'C:\\docs'\n    Lines.Strings = (\n      '# Title'\n      ''\n      'Text with a [link](notes/a.md) and `code`.'\n    )\n  end\nend\n";
        let r = crate::rfm::load(&mut app, rfm).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let id = app.find_component(r.root.unwrap(), "Doc").unwrap();
        {
            let v = app.get::<MarkdownView>(id).unwrap();
            assert_eq!(
                v.markdown(),
                "# Title\n\nText with a [link](notes/a.md) and `code`."
            );
            assert_eq!(v.base_path(), "C:\\docs");
            // A document starts at its top, not at the end as a chat does.
            assert_eq!(v.top_offset(), 0);
            assert!(!v.following());
            assert_eq!(
                v.resolve_path("notes/a.md"),
                Path::new("C:\\docs").join("notes/a.md").to_string_lossy()
            );
        }
        // Saved again, it reads back the same.
        let text = crate::rfm::write(&app, r.root.unwrap());
        assert!(text.contains("Lines.Strings = ("), "{text}");
        let mut app2 = App::headless();
        let r2 = crate::rfm::load(&mut app2, &text).unwrap();
        let id2 = app2.find_component(r2.root.unwrap(), "Doc").unwrap();
        assert_eq!(
            app2.get::<MarkdownView>(id2).unwrap().markdown(),
            app.get::<MarkdownView>(id).unwrap().markdown()
        );
        // The run-time property and the methods.
        app.with_taken_as::<MarkdownView, _>(id, |app, v| {
            v.set_prop("Markdown", Value::Str("one\n\ntwo".into()))
                .unwrap();
            assert_eq!(v.lines(), ["one", "", "two"]);
            v.append_markdown(app, " more");
            assert_eq!(v.markdown(), "one\n\ntwo more");
            assert_eq!(v.plain_text(app), "one\n\ntwo more");
            v.select_all(app);
            assert_eq!(v.selection_text(app), "one\n\ntwo more");
            v.set_markdown_in(app, "");
            assert!(v.is_empty() && v.markdown().is_empty());
        });
    }

    #[test]
    fn files_load_and_anchors_scroll() {
        let mut app = App::headless();
        let dir = std::env::temp_dir().join(format!("ccl-mdview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let body: String = (0..60).map(|i| format!("paragraph {i}\n\n")).collect();
        std::fs::write(
            dir.join("a.md"),
            format!("\u{feff}# Top\n\n{body}## The End\n\nlast\n"),
        )
        .unwrap();
        let mut v = MarkdownView::default();
        v.ctl.set_width(300);
        v.ctl.set_height(150);
        v.load_from_file(&mut app, &dir.join("a.md")).unwrap();
        assert!(v.markdown().starts_with("# Top"), "BOM dropped");
        assert_eq!(Path::new(v.base_path()), dir);
        assert_eq!(v.top_offset(), 0);
        assert!(v.total_height_px() > 150);
        assert!(v.scroll_to_anchor(&app, "#the-end"));
        assert!(v.top_offset() > 0);
        assert!(!v.scroll_to_anchor(&app, "#nope"));
        v.save_to_file(&dir.join("b.md")).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("b.md")).unwrap(),
            v.markdown()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "reflect-methods")]
    #[test]
    fn link_clicks_carry_the_kind_and_the_methods_work_by_name() {
        use crate::controls::Control;
        use crate::methods::{Arg, call};
        use crate::types::{MouseButton, ShiftState};
        use std::cell::RefCell;
        use std::rc::Rc;
        let mut app = App::headless();
        let id = app.create::<MarkdownView>(None).id();
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let l = log.clone();
        app.with_taken_as::<MarkdownView, _>(id, |app, v| {
            v.ctl.set_width(400);
            v.ctl.set_height(200);
            v.on_link.set(move |_, _, a| {
                l.borrow_mut().push(format!(
                    "{} {} {} {}",
                    a.url,
                    a.kind_name(),
                    a.file_path(),
                    a.file_line()
                ))
            });
            v.set_markdown_in(app, "See [web](https://x.org) and [file](src/a.rs:12).");
        });
        call(
            &mut app,
            id,
            "SetMarkdown",
            &[Arg::Str(
                "A [one](https://x.org) and [two](src/a.rs:12).".into(),
            )],
        )
        .unwrap();
        assert_eq!(
            call(&mut app, id, "Markdown", &[]).unwrap().to_text(),
            "A [one](https://x.org) and [two](src/a.rs:12)."
        );
        assert_eq!(
            call(&mut app, id, "PlainText", &[]).unwrap().to_text(),
            "A one and two."
        );
        // Click each link (found by probing the first line).
        app.with_taken_as::<MarkdownView, _>(id, |app, v| {
            for want in ["https://x.org web  0", "src/a.rs:12 file src/a.rs 12"] {
                let m = app.metrics();
                let x = (0..400).find(|&x| matches!(v.hit_info(app, x, 6), Some(h) if h.link.as_deref().is_some_and(|u| want.starts_with(u)))).expect(want);
                let _ = m;
                let mut down = crate::messages::MouseArgs { button: MouseButton::Left, shift: ShiftState::default(), x, y: 6 };
                v.mouse_down(app, &mut down);
                let mut up = down.clone();
                v.mouse_up(app, &mut up);
            }
        });
        assert_eq!(
            *log.borrow(),
            ["https://x.org web  0", "src/a.rs:12 file src/a.rs 12"]
        );
    }
}
