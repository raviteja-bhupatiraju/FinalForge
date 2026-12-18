//! The Markdown viewer: a Markdown file (`.md`, `.markdown`...) opens with two tabs under its
//! editor, "Text" (the code editor, highlighted, editable) and "Rendered" (a read-only view of
//! the same, unsaved text), and a third, "Side by Side", with both.  The rendered view follows
//! the editor's text a moment after each edit and keeps its scroll place; it takes the editor's
//! colors (light, dark, a VS Code theme), so the IDE's look is its look.  Links: web addresses
//! open in the browser, relative files in the IDE (a Markdown file opens at its heading when the
//! link has `#heading`), `#heading` scrolls.  Images are shown as their alternative text and
//! open their file when clicked.
//!
//! View > Markdown Preview (Shift+Ctrl+V) flips between Text and Rendered.  Tools > Options >
//! Markdown turns the viewer off (the file is then a plain code tab) and says which tab a
//! Markdown file opens on.  The rendering is `ccl`'s `MarkdownView` (also the assistant's chat).

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use ccl::comctrls::{TabControl, TabPosition};
use ccl::extra::markdownview::{Block, LinkKind, classify_link, parse};
use ccl::extra::{CodeEdit, MarkdownView, MdDoc, TextPos};
use ccl::stdctrls::{CheckBox, ComboBox};

pub const TOGGLE: &str = "Markdown.TogglePreview";
/// `false` turns the viewer off.
pub const SET_ENABLED: &str = "markdown.enabled";
/// `text` (default), `rendered` or `split`: the tab a Markdown file opens on.
pub const SET_DEFAULT: &str = "markdown.default_tab";

const COMMANDS: &[CommandSpec] = &[CommandSpec::new(TOGGLE, "&Markdown Preview")
    .menu("&View")
    .group(FEATURE_GROUP)
    .key("Shift+Ctrl+V")];

/// The editor's text shows in the rendered view this long after the last edit.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// Whether the viewer is for `path`: a Markdown file by its name.
pub fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mkd" | "mkdn" | "mdown"
        )
    })
}

/// Which tab of a Markdown document shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Text,
    Rendered,
    Split,
}

impl Mode {
    fn index(self) -> i32 {
        match self {
            Mode::Text => 0,
            Mode::Rendered => 1,
            Mode::Split => 2,
        }
    }
    fn from_index(i: i32) -> Mode {
        match i {
            1 => Mode::Rendered,
            2 => Mode::Split,
            _ => Mode::Text,
        }
    }
    fn setting(self) -> &'static str {
        match self {
            Mode::Text => "text",
            Mode::Rendered => "rendered",
            Mode::Split => "split",
        }
    }
    fn from_setting(s: Option<&str>) -> Mode {
        match s {
            Some("rendered") => Mode::Rendered,
            Some("split") => Mode::Split,
            _ => Mode::Text,
        }
    }
}

/// The GitHub-style anchor of a heading: lower case, spaces to hyphens, punctuation dropped.
pub fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else if c.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

/// The headings of Markdown `text`: their anchors (repeats get `-1`, `-2`...) and the index of their block.
pub fn anchors_of(text: &str) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for (i, (b, _)) in parse(text).iter().enumerate() {
        if let Block::Heading(_, spans) = b {
            let base = slug(&spans.iter().map(|s| s.text.as_str()).collect::<String>());
            let n = out
                .iter()
                .filter(|(a, _)| {
                    a == &base
                        || a.strip_prefix(&format!("{base}-"))
                            .is_some_and(|r| r.parse::<u32>().is_ok())
                })
                .count();
            out.push((if n == 0 { base } else { format!("{base}-{n}") }, i));
        }
    }
    out
}

/// `target` (a link in the Markdown file `from`) as a file path: relative to the file's folder, `.` and `..` resolved.
pub fn resolve_relative(from: &Path, target: &str) -> PathBuf {
    let t = Path::new(target);
    let joined = if t.is_absolute() {
        t.to_path_buf()
    } else {
        from.parent().unwrap_or(Path::new("")).join(t)
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A Markdown document's page: the editor, the tab strip, the rendered view.
pub struct MdPage {
    pub path: PathBuf,
    pub page: Handle<TabSheet>,
    pub editor: Handle<CodeEdit>,
    pub tabs: Handle<TabControl>,
    pub view: Handle<MarkdownView>,
    pub mode: Mode,
    doc: MdDoc,
    /// The editor changed at this moment and the view has not caught up.
    dirty: Option<Instant>,
    /// The view has shown the editor's text at least once.
    rendered: bool,
    anchors: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct MarkdownFeature {
    pub pages: Vec<MdPage>,
    /// The last link followed (tests and the status bar).
    pub last_link: Option<String>,
}

impl IdeFeature for MarkdownFeature {
    fn id(&self) -> &'static str {
        "markdown"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(MarkdownOptions::default())]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd != TOGGLE {
            return;
        }
        let Some(path) = ide.active_path(app) else {
            return ide.set_status(app, "Open a Markdown file first.");
        };
        match self.page_index(&path) {
            Some(k) => {
                let next = if self.pages[k].mode == Mode::Rendered {
                    Mode::Text
                } else {
                    Mode::Rendered
                };
                self.set_mode(ide, app, &path, next);
            }
            None if is_markdown(&path) => ide.set_status(
                app,
                "The Markdown viewer is off (Tools > Options > Markdown).",
            ),
            None => ide.set_status(app, "Not a Markdown file."),
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } => self.attach(ide, app, path, *editor),
            IdeEvent::FileClosed(path) => self.pages.retain(|p| !workspace_same(&p.path, path)),
            IdeEvent::FileEdited(path) => {
                if let Some(k) = self.page_index(path) {
                    self.pages[k].dirty.get_or_insert_with(Instant::now);
                    // Edits made while the view shows come through the idle debounce.
                }
            }
            IdeEvent::ActiveFileChanged(Some(path)) => {
                // The hidden editor has the keyboard after an open: the view takes it.
                if let Some(k) = self.page_index(path)
                    && self.pages[k].mode == Mode::Rendered
                    && app.focused() == Some(self.pages[k].editor.id())
                {
                    app.set_focus(self.pages[k].view.id());
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, _ide: &mut Ide, app: &mut App) {
        self.pages.retain(|p| app.exists(p.page.id()));
        for k in 0..self.pages.len() {
            if self.pages[k].mode == Mode::Text {
                continue;
            }
            let due = self.pages[k].dirty.is_some_and(|t| t.elapsed() >= DEBOUNCE);
            if due {
                self.render_page(app, k);
            }
            self.sync_look(app, k);
        }
    }
}

impl MarkdownFeature {
    fn page_index(&self, path: &Path) -> Option<usize> {
        self.pages
            .iter()
            .position(|p| workspace_same(&p.path, path))
    }

    /// The page of `path`, when it is a Markdown document with the viewer.
    pub fn page_of(&self, path: &Path) -> Option<&MdPage> {
        self.page_index(path).map(|k| &self.pages[k])
    }

    /// Adds the tab strip and the view to the page of a Markdown file.
    fn attach(&mut self, ide: &mut Ide, app: &mut App, path: &Path, editor: Handle<CodeEdit>) {
        if !is_markdown(path)
            || ide.feature_setting(SET_ENABLED) == Some("false")
            || self.page_index(path).is_some()
        {
            return;
        }
        let Some(i) = ide
            .docs
            .iter()
            .position(|d| d.editor.id() == editor.id() && !d.view)
        else {
            return;
        };
        let page = ide.docs[i].page;
        let me = ide.component_id();
        let tabs = app.create_control::<TabControl>(Some(me), page.id());
        {
            let t = &mut app[tabs];
            t.set_tab_position(TabPosition::Bottom);
            t.set_tabs(vec![
                "Text".into(),
                "Rendered".into(),
                "Side by Side".into(),
            ]);
            t.ctl.set_align(Align::Bottom);
            t.ctl.set_height(t.tab_height() + 6);
            t.ctl.set_accessible_name("Markdown view");
        }
        let view = app.create_control::<MarkdownView>(Some(me), page.id());
        let doc = MdDoc::new("");
        {
            let v = &mut app[view];
            v.ctl.set_align(Align::Client);
            v.ctl.set_visible(false);
            v.set_gutter(24);
            v.ctl.set_accessible_name("Rendered Markdown");
        }
        app.with_taken_as::<MarkdownView, _>(view.id(), |app, v| {
            v.set_items(app, vec![doc.clone()]);
            // A document reads from its top (a chat follows its end).
            v.scroll_to_top();
        });
        app[tabs].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<MarkdownFeature, _>(app, me, |f, ide, app| {
                    f.tab_changed(ide, app, sid)
                });
            });
        });
        app[view].on_link.set(move |app, sender, a| {
            let (sid, url) = (sender.base().id(), a.url.clone());
            app.defer_until_back(sid, move |app| {
                with_feature::<MarkdownFeature, _>(app, me, |f, ide, app| {
                    f.link_clicked(ide, app, sid, &url)
                });
            });
        });
        app[view].on_hover_link.set(move |app, _, a| {
            let url = a.url.clone();
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.set_status(app, url));
        });
        self.pages.push(MdPage {
            path: path.to_path_buf(),
            page,
            editor,
            tabs,
            view,
            mode: Mode::Text,
            doc,
            dirty: Some(Instant::now()),
            rendered: false,
            anchors: Vec::new(),
        });
        let want = Mode::from_setting(ide.feature_setting(SET_DEFAULT));
        let k = self.pages.len() - 1;
        if want != Mode::Text {
            self.show(ide, app, k, want);
        }
    }

    fn tab_changed(&mut self, ide: &mut Ide, app: &mut App, tabs: ComponentId) {
        let Some(k) = self.pages.iter().position(|p| p.tabs.id() == tabs) else {
            return;
        };
        let mode = Mode::from_index(app[self.pages[k].tabs].tab_index());
        self.show(ide, app, k, mode);
    }

    /// Shows tab `mode` of `path`'s document.
    pub fn set_mode(&mut self, ide: &mut Ide, app: &mut App, path: &Path, mode: Mode) {
        if let Some(k) = self.page_index(path) {
            app[self.pages[k].tabs].set_tab_index(mode.index());
            self.show(ide, app, k, mode);
        }
    }

    fn show(&mut self, _ide: &mut Ide, app: &mut App, k: usize, mode: Mode) {
        let (editor, view, page) = (self.pages[k].editor, self.pages[k].view, self.pages[k].page);
        self.pages[k].mode = mode;
        app[self.pages[k].tabs].set_tab_index(mode.index());
        // The view shows the text as it is now (an edit while it was hidden is not yet in it).
        if mode != Mode::Text {
            self.render_page(app, k);
        }
        match mode {
            Mode::Text => {
                app[view].ctl.set_visible(false);
                app[editor].ctl.set_visible(true);
            }
            Mode::Rendered => {
                app[view].ctl.set_align(Align::Client);
                app[editor].ctl.set_visible(false);
                app[view].ctl.set_visible(true);
            }
            Mode::Split => {
                let half = (app[page].ctl.width() / 2).max(120);
                app[view].ctl.set_align(Align::Right);
                app[view].ctl.set_width(half);
                app[editor].ctl.set_visible(true);
                app[view].ctl.set_visible(true);
            }
        }
        let target = if mode == Mode::Rendered {
            view.id()
        } else {
            editor.id()
        };
        let tabs = self.pages[k].tabs.id();
        if app
            .focused()
            .is_some_and(|f| f == editor.id() || f == view.id() || f == tabs)
        {
            app.set_focus(target);
        }
    }

    /// The editor's text into the view (scroll place and selection stay where the text allows).
    fn render_page(&mut self, app: &mut App, k: usize) {
        let p = &mut self.pages[k];
        p.dirty = None;
        let text = app[p.editor].text();
        let changed = p.doc.set_text(&text);
        if changed || !p.rendered {
            p.anchors = anchors_of(&text);
        }
        p.rendered = true;
        let theme = app[p.editor].theme().clone();
        let view = p.view;
        app.with_taken_as::<MarkdownView, _>(view.id(), |app, v| {
            if v.theme() != theme {
                v.set_theme(theme);
            }
            v.sync(app);
        });
    }

    /// The view follows the editor's colors, and half the page in Side by Side.
    fn sync_look(&mut self, app: &mut App, k: usize) {
        let p = &self.pages[k];
        let theme = app[p.editor].theme().clone();
        if app[p.view].theme() != theme {
            app[p.view].set_theme(theme);
        }
        if p.mode == Mode::Split {
            let half = (app[p.page].ctl.width() / 2).max(120);
            if app[p.view].ctl.width() != half {
                app[p.view].ctl.set_width(half);
            }
        }
    }

    /// Scrolls the view of page `k` to the heading `anchor`; whether there is one.
    pub fn scroll_to_anchor(&mut self, app: &mut App, k: usize, anchor: &str) -> bool {
        let want = slug(anchor.trim_start_matches('#'));
        let Some(block) = self.pages[k]
            .anchors
            .iter()
            .find(|(a, _)| *a == want)
            .map(|(_, b)| *b)
        else {
            return false;
        };
        let view = self.pages[k].view;
        // The blocks above are only estimated until they were laid out: twice.
        app.with_taken_as::<MarkdownView, _>(view.id(), |app, v| {
            v.scroll_to_block(app, 0, block);
            v.sync(app);
            v.scroll_to_block(app, 0, block);
        });
        true
    }

    fn link_clicked(&mut self, ide: &mut Ide, app: &mut App, view: ComponentId, url: &str) {
        let Some(k) = self.pages.iter().position(|p| p.view.id() == view) else {
            return;
        };
        let from = self.pages[k].path.clone();
        self.follow(ide, app, &from, url);
    }

    /// Follows `url`, a link of the Markdown file `from`.
    pub fn follow(&mut self, ide: &mut Ide, app: &mut App, from: &Path, url: &str) {
        let url = url.trim();
        self.last_link = Some(url.to_string());
        let (target, frag) = match url.split_once('#') {
            Some((t, f)) => (t, f),
            None => (url, ""),
        };
        if target.is_empty() {
            if let Some(k) = self.page_index(from)
                && !frag.is_empty()
                && !self.scroll_to_anchor(app, k, frag)
            {
                ide.set_status(app, format!("No heading #{frag} in this file."));
            }
            return;
        }
        match classify_link(target) {
            LinkKind::Web => {
                if ide.settings_file.is_some()
                    && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none()
                {
                    ccl::utils::open_url(url);
                }
                ide.set_status(app, format!("Opening {url} in the browser."));
            }
            LinkKind::File { path, line, col } => {
                let (path, line, col) = if frag.is_empty() {
                    (path, line, col)
                } else {
                    (
                        target.split('?').next().unwrap_or(target).to_string(),
                        line,
                        col,
                    )
                };
                let full = resolve_relative(from, &path);
                let line = line.or_else(|| {
                    frag.strip_prefix('L')
                        .and_then(|n| n.split(['-', 'C']).next())
                        .and_then(|n| n.parse().ok())
                });
                if full.is_dir() || !full.exists() {
                    ide.set_status(app, format!("{} was not found.", full.display()));
                    return;
                }
                if is_image(&full) {
                    if ide.settings_file.is_some()
                        && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none()
                    {
                        ccl::utils::open_document(&full.to_string_lossy());
                    }
                    ide.set_status(app, format!("Opened the image {}.", full.display()));
                    return;
                }
                let at = line.map(|l: usize| {
                    TextPos::new(l.saturating_sub(1), col.unwrap_or(1).saturating_sub(1))
                });
                ide.open_file(app, &full, at);
                if !frag.is_empty()
                    && is_markdown(&full)
                    && let Some(k) = self.page_index(&full)
                {
                    self.render_page(app, k);
                    if self.pages[k].mode != Mode::Text {
                        self.scroll_to_anchor(app, k, frag);
                    }
                }
            }
            LinkKind::Anchor => {}
            LinkKind::Blocked => ide.set_status(
                app,
                format!("The link {url} is not opened: only web addresses and files are."),
            ),
        }
    }
}

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico"
        )
    })
}

/// Tools > Options > Markdown.
#[derive(Default)]
struct MarkdownOptions {
    enabled: Option<Handle<CheckBox>>,
    default: Option<Handle<ComboBox>>,
}

impl OptionsPage for MarkdownOptions {
    fn caption(&self) -> &str {
        "Markdown"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Markdown files");
        self.enabled = Some(page.check(
            app,
            "Text and Rendered tabs for Markdown files (.md, .markdown)",
            values.get(SET_ENABLED) != Some("false"),
        ));
        let at = Mode::from_setting(values.get(SET_DEFAULT)).index();
        self.default = Some(page.combo(
            app,
            "Open on:",
            vec!["Text".into(), "Rendered".into(), "Side by Side".into()],
            at,
            Width::Fixed(200),
        ));
        page.note(app, "View > Markdown Preview (Shift+Ctrl+V) flips between Text and Rendered. Files already open keep their tabs until reopened.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.enabled {
            values.set(SET_ENABLED, if app[c].checked() { "true" } else { "false" });
        }
        if let Some(c) = self.default {
            values.set(SET_DEFAULT, Mode::from_index(app[c].item_index()).setting());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_files_are_found_by_extension() {
        for n in ["a.md", "A.MD", "x/readme.markdown", "n.mkd"] {
            assert!(is_markdown(Path::new(n)), "{n}");
        }
        for n in ["a.mdx", "md", "a.txt", "a.rs"] {
            assert!(!is_markdown(Path::new(n)), "{n}");
        }
    }

    #[test]
    fn heading_anchors_follow_github() {
        assert_eq!(slug("Hello, World! 2"), "hello-world-2");
        let a = anchors_of("# Intro\n\ntext\n\n## Usage\n\n## Usage\n\n### `code` Heading\n");
        let names: Vec<&str> = a.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["intro", "usage", "usage-1", "code-heading"]);
        assert_eq!(a[0].1, 0);
        assert!(a[1].1 > a[0].1);
    }

    #[test]
    fn relative_links_resolve_against_the_file() {
        let from = Path::new("/p/docs/guide/a.md");
        assert_eq!(
            resolve_relative(from, "b.md"),
            PathBuf::from("/p/docs/guide/b.md")
        );
        assert_eq!(
            resolve_relative(from, "../img/x.png"),
            PathBuf::from("/p/docs/img/x.png")
        );
        assert_eq!(
            resolve_relative(from, "./sub/../c.md"),
            PathBuf::from("/p/docs/guide/c.md")
        );
        assert_eq!(
            resolve_relative(from, "/abs/d.md"),
            PathBuf::from("/abs/d.md")
        );
    }

    #[test]
    fn modes_round_trip() {
        for m in [Mode::Text, Mode::Rendered, Mode::Split] {
            assert_eq!(Mode::from_index(m.index()), m);
            assert_eq!(Mode::from_setting(Some(m.setting())), m);
        }
        assert_eq!(Mode::from_setting(None), Mode::Text);
    }
}
