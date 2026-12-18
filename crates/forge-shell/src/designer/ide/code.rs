//! The IDE's code side: source files open in editor tabs beside the
//! designer, the Projects tree, Quick Open (Ctrl+P), Find in Files
//! (Shift+Ctrl+F), Go to Line (Ctrl+G) and Back/Forward navigation.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::*;
use crate::designer::textfile::{self, Decoded, Indent, TextFormat};
use crate::designer::workspace::{self, FindOptions, SearchHit};
use ccl::extra::{CodeEdit, CodeLanguage, TextPos};
use features::searchview::Replaced;

mod recent_locations;

/// A file open in an editor tab.
pub struct OpenDoc {
    pub path: PathBuf,
    pub page: Handle<TabSheet>,
    pub editor: Handle<CodeEdit>,
    /// How the file is stored (encoding, byte order mark, line ends):
    /// saving writes it so.
    pub format: TextFormat,
    /// The indentation the file uses (detected; the user may change it);
    /// `None`: spaces as the options say.
    pub indent: Option<Indent>,
    /// What to tell the user about the file when it opens (shown once).
    pub(super) oddity: Option<String>,
    /// Characters of the file were not valid in its encoding and are
    /// U+FFFD now: saving would lose them for good.
    pub lossy: bool,
    /// The file mixes line end sequences (CRLF and LF): saving writes them all one way, so the
    /// first save asks (SHELL-07).
    pub mixed_eol: bool,
    /// Modification time when last read or written, to notice outside edits.
    pub(super) stamp: Option<SystemTime>,
    /// What the tab caption shows as modified.
    pub(super) shown_modified: bool,
    /// The bar over the editor saying the file changed (or went) on disk
    /// while it had unsaved edits here (`disk_watch.rs`).
    pub(super) disk_bar: Option<(Handle<Panel>, String)>,
    /// The file was deleted on disk (saving writes it again).
    pub(super) deleted: bool,
    /// SHELL-19: the tab had no unsaved edits when the file went; a recreated file reloads.
    pub(super) clean_when_deleted: bool,
    /// A pinned tab stays at the front of the tabs and survives Close Others, Close to the Right
    /// and Close Saved.
    pub pinned: bool,
    /// A preview tab (italic) is replaced by the next file looked at in the Projects tree; an
    /// edit, a save, a double click or Keep Editor Open makes it a normal tab.
    pub preview: bool,
    /// The caption the tab shows now.
    pub(super) shown_caption: String,
    /// A second tab of a file that is also open in another group (View > Split Editor): the
    /// text, the modified mark and the saves are shared with the other tabs of the file, the
    /// caret and the scrolling are its own.  The language server and the features know the file
    /// through its first, non-view tab.
    pub view: bool,
    /// What EditorConfig says about the file and what the user chose over it (`editorconfig_ui.rs`).
    pub ec: super::editorconfig_ui::DocEc,
}

/// The most matches Find in Files lists (and Replace All confirms).
const FIND_IN_FILES_CAP: usize = 5000;

impl Ide {
    /// The image (of `file_icons`) of a file kind, -1 before the icons exist.
    pub fn kind_image(&self, kind: ccl::filekind::FileKind) -> i32 {
        self.explorer_images
            .get(kind as usize)
            .copied()
            .unwrap_or(-1)
    }

    /// The image of the file or folder at `path`: its kind's icon, a link icon for a symbolic link.
    pub fn path_image(&self, path: &Path) -> i32 {
        self.kind_image(ccl::filekind::path_kind(path, false))
    }

    /// The image of the file called like `path` (by name alone: no file system access, for long lists).
    pub fn name_image(&self, path: &Path) -> i32 {
        let name = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        self.kind_image(ccl::filekind::file_kind(&name))
    }

    /// Shows the icon of document `i`'s file on its tab.
    pub fn refresh_doc_image(&self, app: &mut App, i: usize) {
        let image = self.path_image(&self.docs[i].path);
        app[self.docs[i].page].set_image_index(image);
    }
}

impl OpenDoc {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    }
}

/// The highlighter for a file: its language's
/// ([`crate::lang::Language::highlighting`]), else by its extension.
pub fn language_for(path: &Path) -> CodeLanguage {
    crate::lang::code_language(path)
}

/// What a save does when it needs the user.
#[derive(Clone, Copy, PartialEq)]
enum SaveMode {
    /// Asks, and offers Save As when the file cannot be written.
    OfferOtherName,
    Ask,
    /// Gives up, with the reason.
    Quiet,
}

pub fn stamp_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reads a text file: its text with `\n` line ends, and whether it had
/// `\r\n` ones.
pub fn read_text(path: &Path) -> std::io::Result<(String, bool)> {
    let d = textfile::read(path)?;
    Ok((d.text, d.format.eol == textfile::Eol::CrLf))
}

/// What the user should know about a file as it opens: it is not UTF-8,
/// it has characters that do not belong to its encoding, or breaks the
/// editor treats as line ends.
pub fn file_oddity(path: &Path, d: &Decoded) -> Option<String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if d.lossy {
        Some(format!(
            "{name} is not valid {}: some characters were replaced. Do not save it before choosing the right encoding (the status bar's encoding > Reopen with Encoding).",
            d.format.encoding_label()
        ))
    } else if d.guessed {
        Some(format!(
            "{name} is not UTF-8: shown as {}. If characters look wrong: the status bar's encoding > Reopen with Encoding.",
            d.format.encoding_label()
        ))
    } else if d.unusual_breaks {
        Some(format!(
            "{name} has form feeds or other unusual line breaks: the editor shows them as line ends and saving writes them so."
        ))
    } else if d.mixed_eol {
        Some(format!(
            "{name} mixes line ends (CRLF and LF): saving writes them all as {}. The status bar's line-end item changes that.",
            d.format.eol.label()
        ))
    } else if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        Some(format!(
            "{name} is read-only: it can be edited here, but Save will ask for another name."
        ))
    } else {
        None
    }
}

/// The indentation a new file of `path` starts with when its text does not
/// tell: tabs for the languages that need them (Makefiles, Go), two spaces for Haskell.
pub fn default_indent(path: &Path) -> Option<Indent> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "hs" | "lhs" | "hsc" | "hs-boot" | "cabal") {
        // Haskell's layout rule: two spaces (never a tab, which GHC warns about).
        return Some(Indent {
            tabs: false,
            size: 2,
        });
    }
    (name == "makefile" || name == "gnumakefile" || ext == "mk" || ext == "go").then_some(Indent {
        tabs: true,
        size: 0,
    })
}

/// A component of a polyglot root: its folder name and its languages.
type RootComponent = (String, Vec<crate::lang::project_langs::LanguageId>);

/// What a walk of the project folders found: the tree entries of every root, and per root
/// (path, where its entries start, how many, the components of a polyglot root).
pub struct ExplorerWalk {
    entries: Vec<workspace::TreeEntry>,
    sections: Vec<(PathBuf, usize, usize, Vec<RootComponent>)>,
}

/// The walk of a refresh in the background, if any.
#[derive(Default)]
struct WalkState {
    running: Option<(std::sync::mpsc::Receiver<ExplorerWalk>, Vec<PathBuf>, u64)>,
    rerun: bool,
    /// Counts synchronous refreshes: a walk begun before one is out of date.
    generation: u64,
}

thread_local! {
    static EXPLORER_WALK: std::cell::RefCell<WalkState> = std::cell::RefCell::new(WalkState::default());
}

thread_local! {
    /// The files `open_project_dir` found while looking for forms: the walk that follows reuses them
    /// instead of reading the folder again (SHELL-18).
    static PREWALKED: std::cell::RefCell<Option<(PathBuf, Vec<PathBuf>)>> = const { std::cell::RefCell::new(None) };
}

/// How long opening a project waits for the walk of its folders before it lets the window go on and
/// fills the tree later.
const OPEN_WALK_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// Walks `roots` (the file list Quick Open uses is refreshed too).  No UI state is touched.
pub fn walk_roots(roots: &[PathBuf]) -> ExplorerWalk {
    walk_roots_with(roots, None)
}

/// [`walk_roots`], taking the file list of one root from `pre` when it is for that root.
fn walk_roots_with(roots: &[PathBuf], pre: Option<(PathBuf, Vec<PathBuf>)>) -> ExplorerWalk {
    let mut entries: Vec<workspace::TreeEntry> = Vec::new();
    let mut sections = Vec::new();
    let mut pre = pre;
    for r in roots {
        let files = match pre.take() {
            Some((p, f)) if p == *r => f,
            other => {
                pre = other;
                workspace::project_files(r)
            }
        };
        crate::perf::index::seed(r, &files);
        let part = workspace::project_tree_from(r, files);
        // A project of several languages names its components: the top-level folders that keep a
        // manifest (the Rust crate, the Python package, the web front end) get their language's
        // glyph.  One language: the tree is as it was.
        let components = if crate::lang::project_langs::project_languages(r).len() > 1 {
            crate::lang::project_langs::components(r)
        } else {
            Vec::new()
        };
        sections.push((r.clone(), entries.len(), part.len(), components));
        entries.extend(part);
    }
    ExplorerWalk { entries, sections }
}

impl Ide {
    // ---- documents ---------------------------------------------------------

    /// The index of the open document for `path`.
    pub fn doc_index(&self, path: &Path) -> Option<usize> {
        self.docs
            .iter()
            .position(|d| !d.view && workspace::same_path(&d.path, path))
            .or_else(|| {
                self.docs
                    .iter()
                    .position(|d| workspace::same_path(&d.path, path))
            })
    }

    /// The tabs of the file at `path` (more than one while it is open in several groups).
    pub fn doc_tabs_of(&self, path: &Path) -> Vec<usize> {
        (0..self.docs.len())
            .filter(|i| workspace::same_path(&self.docs[*i].path, path))
            .collect()
    }

    /// The document on the active editor page.
    pub fn active_doc(&self, app: &App) -> Option<usize> {
        let page = self
            .active_group(app)
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page())?;
        self.docs.iter().position(|d| d.page.id() == page)
    }

    /// The editor group document `i`'s tab is in.
    pub fn doc_group(&self, app: &App, i: usize) -> Option<Handle<PageControl>> {
        app.control(self.docs[i].page.id())
            .and_then(|c| c.ctl().parent())
            .map(Handle::from_id)
    }

    /// The editor of the document on the active page.
    pub fn active_editor(&self, app: &App) -> Option<Handle<CodeEdit>> {
        self.active_doc(app).map(|i| self.docs[i].editor)
    }

    /// Opens `path` in an editor tab (or brings its tab forward), with the
    /// caret at `at` (0-based line and column) when given.  A form file
    /// opens in the designer instead.  Returns whether it is open.
    pub fn open_file(&mut self, app: &mut App, path: &Path, at: Option<TextPos>) -> bool {
        // The editor must show: a maximized tool window gives the layout back.
        self.restore_pane_max(app);
        // Opening a file for real (not looking at it) makes its preview tab a normal one.
        if let Some(i) = self.doc_index(path).filter(|i| self.docs[*i].preview) {
            self.keep_doc_open(app, i);
        }
        // While the assistant works the file opens, the focus stays.
        if self.assistant_holds_ui(app) {
            let focus = app.focused();
            let open = self.open_file_now(app, path, at);
            if let Some(f) = focus.filter(|f| app.exists(*f)) {
                app.set_focus(f);
            }
            return open;
        }
        self.open_file_now(app, path, at)
    }

    /// A very large file is read and laid out on the UI thread.  Past the Large File Mode threshold
    /// (5 MB) it opens with the costly features off (see `features/largefile.rs`); past the ceiling
    /// (512 MB) it is not opened in a tab at all.  With the mode turned off, files over 32 MB ask first.
    fn check_file_size(&mut self, app: &mut App, path: &Path) -> std::io::Result<()> {
        use features::largefile::{self, Class, Limits};
        const BIG_FILE: u64 = 32 << 20;
        let Ok(len) = std::fs::metadata(path).map(|m| m.len()) else {
            return Ok(());
        };
        let limits = Limits::from_ide(self);
        let class = limits.classify(len);
        largefile::mark(path, class == Class::Large);
        let refuse = |msg: String| Err(std::io::Error::other(msg));
        match class {
            Class::TooBig => {
                return refuse(format!(
                    "it is {} MB, too large for an editor tab",
                    len >> 20
                ));
            }
            Class::Large => {
                self.set_status(
                    app,
                    format!(
                        "Large File Mode: {} is {} MB, so highlighting, folding, the minimap and the language server are off for it. Click Large file in the status bar to turn them on.",
                        path.display(),
                        len >> 20
                    ),
                );
                return Ok(());
            }
            Class::Normal => {}
        }
        if !limits.enabled && len > BIG_FILE {
            let r = app.message_dlg(
                "Final Forge",
                &format!(
                    "{} is {} MB. Opening it may take a while and the IDE will not respond meanwhile. Open it anyway?",
                    path.display(),
                    len >> 20
                ),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                return refuse("opening it was canceled".to_string());
            }
        }
        Ok(())
    }

    /// Whether `path` may open as text: a file that looks binary (a NUL early on, no UTF-16 mark)
    /// shows as garbage and saving it back would damage it.  A preview (one click in the tree)
    /// refuses; opening for real, and a session restore, ask or skip.
    fn binary_file_may_open(&mut self, app: &mut App, path: &Path, preview: bool) -> bool {
        use std::io::Read;
        let mut head = Vec::new();
        let read = std::fs::File::open(path).and_then(|f| f.take(8000).read_to_end(&mut head));
        if read.is_err() || !textfile::looks_binary(&head) {
            return true;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if preview {
            self.set_status(
                app,
                format!("{name} is a binary file; double-click to open it as text anyway."),
            );
            return false;
        }
        if self.restoring_session {
            return false;
        }
        let r = app.message_dlg(
            "Final Forge",
            &format!("{name} looks like a binary file. Opening it as text shows garbage, and saving it would damage it.\n\nOpen it as text anyway?"),
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        r == ModalResult::Yes
    }

    pub fn open_file_now(&mut self, app: &mut App, path: &Path, at: Option<TextPos>) -> bool {
        // A diagram file opens as its diagram.
        if crate::designer::uml::diagram::is_diagram_file(path) {
            return self.uml_open_diagram(app, path);
        }
        if self.features_form_file(path) {
            let current = self
                .with_surface(app, |_, s| s.designer.file_name.clone())
                .flatten();
            if current
                .as_deref()
                .is_some_and(|c| workspace::same_path(Path::new(c), path))
                && self.features_form_active()
            {
                self.show_design_page(app);
                return true;
            }
            if !self.confirm_discard(app) {
                return false;
            }
            if self.load(app, &path.to_string_lossy()) {
                return true;
            }
            // The designer could not show it (no server, or text that does not parse): a code tab opens it.
        } else if super::rfm_edit::is_rfm(path) {
            let current = self
                .with_surface(app, |_, s| s.designer.file_name.clone())
                .flatten();
            if current
                .as_deref()
                .is_some_and(|c| workspace::same_path(Path::new(c), path))
            {
                self.show_design_page(app);
                return true;
            }
            if !self.confirm_discard(app) {
                return false;
            }
            return self.load(app, &path.to_string_lossy());
        }
        let from = self.current_location(app);
        let in_active_group = self
            .active_group(app)
            .and_then(|g| self.doc_index_in_group(app, path, g));
        let i = match in_active_group.or_else(|| self.doc_index(path)) {
            Some(i) => i,
            None => {
                if !self.binary_file_may_open(app, path, false) {
                    return false;
                }
                match self
                    .check_file_size(app, path)
                    .and_then(|()| self.ec_read(path))
                {
                    Ok(d) => self.new_doc(app, path, d),
                    Err(e) => {
                        self.set_status(app, format!("Could not open {}: {e}", path.display()));
                        return false;
                    }
                }
            }
        };
        // A lone file (no project, no form of its own): the blank form's Design and text tabs
        // would only sit in the tab strip; a form opened or created brings them back.
        if self.project_root.is_none()
            && !self.form_closed
            && self
                .with_surface(app, |_, s| {
                    s.designer.file_name.is_none() && !s.designer.modified
                })
                .unwrap_or(false)
        {
            self.set_form_shown(app, false);
        }
        let (page, editor) = (self.docs[i].page, self.docs[i].editor);
        if let Some(pc) = self.doc_group(app, i).or(self.editor_pages) {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page.id())));
        }
        if let Some(p) = at {
            app[editor].goto(p);
            if let Some(from) = from {
                self.push_location(from);
            }
        }
        app.set_focus(editor.id());
        self.set_status(app, self.docs[i].path.display().to_string());
        if let Some(note) = self.docs[i].oddity.take() {
            self.set_status(app, note);
        }
        // The page control's own change event comes later (or, selecting the
        // page that is in front already, not at all): the features learn
        // which file is in front now.
        self.features_active_changed(app);
        true
    }

    /// Makes the tab and the editor control for a file in group `pages`, with the IDE's hooks.
    pub fn make_editor_tab(
        &mut self,
        app: &mut App,
        path: &Path,
        pages: Handle<PageControl>,
    ) -> (Handle<TabSheet>, Handle<CodeEdit>) {
        let me = self.me();
        let page = app.create_control::<TabSheet>(Some(me), pages.id());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        app[page].set_caption(name);
        app[page].set_image_index(self.path_image(path));
        app[pages].set_images(self.file_icons);
        let editor = app.create_control::<CodeEdit>(Some(me), page.id());
        {
            let e = &mut app[editor];
            e.set_align(Align::Client);
            e.set_border_style(BorderStyle::None);
            e.set_language(language_for(path));
            e.set_highlighter(crate::lang::custom_highlighter(path));
            e.on_paste.set(move |app, sender, range| {
                let (sid, range) = (sender.base().id(), *range);
                app.defer_until_back(sid, move |app| {
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.format_pasted(app, sid, range)
                        });
                    });
                });
            });
            e.ctl.on_enter.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.note_editor_focus(app, sid));
                });
            });
            e.on_change.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    // The IDE itself may be the one editing (Format, Rename, Quick Fix,
                    // Clippy's fixes come through its own methods): `with_taken_as` finds it
                    // taken and did nothing, so the language server never heard of the change
                    // and the tab did not show it, until the next key.  Wait for it to be back.
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.doc_changed(app, sid));
                    });
                });
            });
        }
        features::clipboardhistory::connect(self, app, editor);
        (page, editor)
    }

    /// Creates the tab and editor of a newly opened file.
    pub fn new_doc(&mut self, app: &mut App, path: &Path, d: Decoded) -> usize {
        let pages = self
            .active_group(app)
            .or(self.editor_pages)
            .expect("the editor pages exist");
        let (page, editor) = self.make_editor_tab(app, path, pages);
        // The tabs stay tabs, and the file's indentation decides how Tab and
        // indenting write: before the text goes in.
        // (What the file says wins, then the workspace's tab width for its root, then the language's habit.)
        let from_workspace = || {
            self.root_setting(path, "editor.tabSize")
                .and_then(|v| v.as_u64())
                .map(|n| Indent {
                    tabs: false,
                    size: (n as usize).clamp(1, 16),
                })
        };
        let indent = textfile::detect_indent(&d.text)
            .or_else(from_workspace)
            .or_else(|| default_indent(path));
        self.apply_editor_options_to(app, editor.id());
        self.apply_indent_to(app, editor.id(), indent);
        app[editor].set_text(&d.text);
        app[editor].set_modified(false);
        let oddity = file_oddity(path, &d);
        self.docs.push(OpenDoc {
            path: path.to_path_buf(),
            page,
            editor,
            format: d.format,
            indent,
            oddity,
            lossy: d.lossy,
            mixed_eol: d.mixed_eol,
            stamp: stamp_of(path),
            shown_modified: false,
            disk_bar: None,
            deleted: false,
            clean_when_deleted: false,
            pinned: false,
            preview: false,
            shown_caption: String::new(),
            view: false,
            ec: Default::default(),
        });
        let i = self.docs.len() - 1;
        // The .editorconfig files that govern the file (indentation, line end, encoding, ruler).
        self.ec_apply_doc(app, i);
        self.doc_opened(app, i);
        self.features_doc_opened(app, i);
        if rfm_edit::is_rfm(path) {
            self.rfm_lint(app, editor.id());
        }
        i
    }

    /// The code editors show (or hide) their inlay type hints as the
    /// settings say, and View > Inlay Type Hints and its button agree.
    pub fn show_inlay_hints(&mut self, app: &mut App) {
        let on = !self.settings.no_inlay_hints;
        for d in &self.docs {
            app[d.editor].set_show_inlay_hints(on);
        }
        self.set_toggle(app, IdeCommand::ToggleInlayHints, on);
    }

    /// File > Close Project: the code tabs close (asking about unsaved
    /// ones), rust-analyzer stops, the Projects tree empties and the
    /// designer gets a new form.
    pub fn close_project(&mut self, app: &mut App) {
        let Some(dir) = self
            .current_project(app)
            .or_else(|| self.project_root.clone())
        else {
            self.set_status(app, "No project is open.");
            return;
        };
        if !self.confirm_discard(app)
            || !self.confirm_close_docs(app)
            || !self.project_leaving(app, None)
        {
            return;
        }
        self.close_project_now(app);
        self.set_status(app, format!("Closed the project {}.", dir.display()));
    }

    /// Closes the project without asking (the caller has).
    pub fn close_project_now(&mut self, app: &mut App) {
        // A project in the temporary folder is not kept (File > Save moved it out first, and the callers asked about unsaved work): note it before the state is reset.
        let scratch = self.in_scratch_project(app);
        let cargo = scratch && Self::scratch_dir().join("Cargo.toml").exists();
        // The project's build and program stop with it.
        for job in [self.build_job.take(), self.run_job.take()]
            .into_iter()
            .flatten()
        {
            job.kill();
        }
        while let Some(i) = self.docs.len().checked_sub(1) {
            self.close_doc(app, i, false);
        }
        // The designer keeps a blank form, hidden, for the next New Form.
        self.new_form(app);
        self.set_form_shown(app, false);
        self.file_stamp = None;
        self.folder_opened = false;
        self.scratch_project = None;
        self.scratch_made = None;
        self.set_project_root(app, None);
        if scratch {
            // Its folder is emptied (what cargo built stays for the next Rust project: the next build is quick); a folder a program or language server still holds is emptied by the next New Items.
            if Self::clear_scratch().is_ok() && !cargo {
                Self::drop_foreign_target(&Self::scratch_dir());
            }
        }
    }

    /// Shows the form being designed (its Design and text tabs, the
    /// structure and the inspector), or, after Close Project, none.
    pub fn set_form_shown(&mut self, app: &mut App, shown: bool) {
        if self.form_closed == !shown {
            return;
        }
        self.form_closed = !shown;
        if !shown {
            // No form: its pages leave whatever group they were beside (that group closes).
            self.designer_pages_home(app);
        }
        for p in [self.design_page, self.rfm_page].into_iter().flatten() {
            app[p].set_tab_visible(shown);
        }
        if let Some(pc) = self.editor_pages {
            let page = if shown {
                self.design_page.map(|p| p.id())
            } else {
                self.docs
                    .iter()
                    .rev()
                    .map(|d| d.page.id())
                    .find(|p| app.control(*p).and_then(|c| c.ctl().parent()) == Some(pc.id()))
            };
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, page));
        }
        if !shown {
            // Nothing of a form stays visible, whatever the page control does with no page chosen.
            for p in [
                self.design_page.map(|p| p.id()),
                self.rfm_page.map(|p| p.id()),
            ]
            .into_iter()
            .flatten()
            {
                if let Some(c) = app.control_mut(p) {
                    c.ctl_mut().set_visible(false);
                }
            }
            if let Some(pc) = self.editor_pages {
                self.remove_group_if_empty(app, pc);
            }
        }
        if shown {
            if let Some((d, r)) = self.pending_designer.take() {
                self.apply_designer_placement(app, d, r);
            }
            self.sync_empty_states(app);
            self.refresh(app);
            return;
        }
        if let Some(t) = self.structure {
            app[t].items.clear();
        }
        if let Some(cb) = self.selector {
            app[cb].items_mut().clear();
        }
        self.rows.clear();
        for g in [self.inspector, self.events].into_iter().flatten() {
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
                pg.set_targets(app, None, Vec::new())
            });
        }
        self.form.set_caption("Final Forge");
        // The form's position and size leave the status bar (a code tab has its own panels).
        if self.active_doc(app).is_none()
            && let Some(sb) = self.status.and_then(|s| app.get_mut::<StatusBar>(s))
        {
            for i in 0..3 {
                sb.set_panel_text(i, "");
            }
        }
        self.sync_empty_states(app);
    }

    /// The editor area and the Structure pane say what to do while they have nothing to show (no
    /// form, no file): a plain label instead of the page or the tree.
    pub fn sync_empty_states(&mut self, app: &mut App) {
        if let (Some(t), Some(l)) = (self.structure, self.empty_structure) {
            if app[t].ctl.visible() == self.form_closed {
                app[t].ctl.set_visible(!self.form_closed);
            }
            if app[l].ctl.visible() != self.form_closed {
                app[l].ctl.set_visible(self.form_closed);
            }
        }
        // The editor area is hidden while a tool window is maximized (the restore brings it back as it was).
        if self.tool_window_maximized() {
            return;
        }
        let groups = self.groups_in_order();
        let any = groups
            .iter()
            .any(|g| !Self::tabbed_pages_of(app, *g).is_empty());
        if let Some(l) = self.empty_editor
            && app[l].ctl.visible() == any
        {
            app[l].ctl.set_visible(!any);
            if !any {
                app.bring_to_front(l.id());
            }
        }
        if groups.len() < 2
            && let Some(first) = self.editor_pages
            && app[first].ctl.visible() != any
        {
            app[first].ctl.set_visible(any);
        }
    }

    /// Sets how an editor writes indentation: tabs or `size` spaces (the
    /// options' tab width when the file says nothing).
    pub fn apply_indent_to(&self, app: &mut App, editor: ComponentId, indent: Option<Indent>) {
        let width = self.settings.editor.tab_width;
        let Some(e) = app.get_mut::<CodeEdit>(editor) else {
            return;
        };
        e.set_keep_tabs(true);
        match indent {
            Some(Indent { tabs: true, size }) => {
                e.set_insert_spaces(false);
                e.set_tab_width(if size > 0 { size.clamp(1, 16) } else { width });
            }
            Some(Indent { size, .. }) => {
                e.set_insert_spaces(true);
                e.set_tab_width(size.clamp(1, 16));
            }
            None => {
                e.set_insert_spaces(true);
                e.set_tab_width(width);
            }
        }
    }

    /// The status bar for the active code tab: line and column, the
    /// language, whether it is modified.
    pub fn update_code_status(&mut self, app: &mut App) {
        let (Some(i), Some(s)) = (self.active_doc(app), self.status) else {
            return;
        };
        let e = &app[self.docs[i].editor];
        // The IDE's own language (Craw borrows Python's grammar, but is not Python).
        let lang = crate::lang::for_path(&self.docs[i].path)
            .map_or_else(|| e.language().name().to_string(), |l| l.name().to_string());
        let (p, modified) = (e.caret(), e.modified());
        let cursors = e.cursor_count();
        let selected_chars = e.selected_char_count();
        let s = &mut app[s];
        s.set_panel_text(
            0,
            caret_info(p.line + 1, p.col + 1, selected_chars, cursors),
        );
        s.set_panel_text(1, lang);
        s.set_panel_text(2, if modified { "Modified" } else { "" });
        // The window says what is open (the designer's title, "Final Forge - Form1", said so
        // for a program that has no form): the project and the file, as the other editors do.
        let file = self.docs[i].name();
        let title = match self.project_root().and_then(|r| r.file_name()) {
            Some(project) => format!(
                "Final Forge - {} - {file}{}",
                project.to_string_lossy(),
                if modified { " *" } else { "" }
            ),
            None => format!("Final Forge - {file}{}", if modified { " *" } else { "" }),
        };
        if self.form.caption() != title {
            self.form.set_caption(title);
        }
    }

    /// An editor's text changed: the tab shows it is modified.
    pub fn doc_changed(&mut self, app: &mut App, editor: ComponentId) {
        let Some(i) = self.docs.iter().position(|d| d.editor.id() == editor) else {
            return;
        };
        self.docs[i].clean_when_deleted = false;
        self.update_doc_caption(app, i);
        self.update_code_status(app);
        self.sync_views(app, editor);
        self.doc_edited(app, i);
        self.uml_doc_changed(i);
        if !self.docs[i].view {
            let path = self.docs[i].path.clone();
            self.feature_event(app, &IdeEvent::FileEdited(&path));
        }
        self.crates_lookup(app, editor, false);
        if self.is_rfm_editor(editor) {
            self.rfm_lint(app, editor);
        }
    }

    pub fn update_doc_caption(&mut self, app: &mut App, i: usize) {
        let modified = app[self.docs[i].editor].modified();
        self.docs[i].shown_modified = modified;
        // An edit makes a preview tab a real one.
        if modified && self.docs[i].preview {
            self.docs[i].preview = false;
        }
        self.refresh_doc_caption(app, i);
    }

    /// The tab's caption and italics from the document's state: the name, a mark when it is
    /// modified, a pin when it is pinned, italics for a preview.
    pub fn refresh_doc_caption(&mut self, app: &mut App, i: usize) {
        let d = &self.docs[i];
        let mut caption = d.name();
        if d.shown_modified {
            caption.push_str(" \u{25CF}");
        }
        if d.pinned {
            caption.insert_str(0, "\u{25AA} ");
        }
        let (page, preview) = (d.page, d.preview);
        if self.docs[i].shown_caption != caption {
            app[page].set_caption(caption.clone());
            self.docs[i].shown_caption = caption;
        }
        app[page].set_tab_italic(preview);
    }

    /// Pins (or unpins) document `i`: a pinned tab moves behind the other pinned ones at the
    /// front and is no longer a preview.
    pub fn set_doc_pinned(&mut self, app: &mut App, i: usize, pinned: bool) {
        if self.docs[i].pinned == pinned {
            return;
        }
        self.docs[i].pinned = pinned;
        if pinned {
            self.docs[i].preview = false;
        }
        self.refresh_doc_caption(app, i);
        let Some(pc) = self.doc_group(app, i).or(self.editor_pages) else {
            return;
        };
        let page = self.docs[i].page.id();
        let order: Vec<ComponentId> = app[pc].pages(app);
        let pinned_pages: Vec<ComponentId> = order
            .iter()
            .copied()
            .filter(|p| *p != page && self.docs.iter().any(|d| d.pinned && d.page.id() == *p))
            .collect();
        // Pinned: right behind the pinned ones; unpinned: right behind them, too (the front of the rest).
        let to = pinned_pages
            .iter()
            .filter_map(|p| order.iter().position(|o| o == p))
            .max()
            .map_or(0, |m| m + 1);
        let to = to.min(order.len().saturating_sub(1));
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.move_page(app, page, to));
    }

    /// Makes a preview tab a normal one (double click, Keep Editor Open).
    pub fn keep_doc_open(&mut self, app: &mut App, i: usize) {
        if self.docs[i].preview {
            self.docs[i].preview = false;
            self.refresh_doc_caption(app, i);
        }
    }

    /// Opens `path` as a preview tab, as a single click in the Projects tree does: the preview
    /// tab that is there (not edited, not pinned) is replaced, and the focus stays where it was.
    /// A file that is open already just comes to the front.
    pub fn open_file_preview(&mut self, app: &mut App, path: &Path) -> bool {
        if self.settings.features.get("files.preview_tabs") == Some("false") {
            return self.open_file(app, path, None);
        }
        let focus = app.focused();
        let existing = self.doc_index(path).is_some();
        if !existing
            && !self.features_form_file(path)
            && !super::rfm_edit::is_rfm(path)
            && !self.binary_file_may_open(app, path, true)
        {
            return false;
        }
        let old = self
            .docs
            .iter()
            .position(|d| d.preview && !d.pinned && !app[d.editor].modified())
            .map(|i| self.docs[i].path.clone());
        let opened = self.open_file_now(app, path, None);
        if opened && !existing {
            if let Some(i) = self.doc_index(path) {
                self.docs[i].preview = true;
                self.refresh_doc_caption(app, i);
            }
            if let Some(old) = old.filter(|o| o != path)
                && let Some(k) = self.doc_index(&old)
            {
                self.close_doc(app, k, false);
            }
        }
        if let Some(f) = focus.filter(|f| app.exists(*f)) {
            app.set_focus(f);
        }
        opened
    }

    /// The tab that stands for the file of tab `i`: its first, non-view tab.
    fn file_tab(&self, i: usize) -> usize {
        self.doc_index(&self.docs[i].path).unwrap_or(i)
    }

    /// Gives every other tab of the file of tab `i` its stored format, its invalid-bytes flag and
    /// its mixed-line-ends flag, so a save from any tab writes what the status bar shows (SHELL-09).
    pub fn share_doc_state(&mut self, i: usize) {
        let path = self.docs[i].path.clone();
        let (format, lossy, mixed) = {
            let d = &self.docs[i];
            (d.format, d.lossy, d.mixed_eol)
        };
        for j in self.doc_tabs_of(&path) {
            if j != i {
                let d = &mut self.docs[j];
                d.format = format;
                d.lossy = lossy;
                d.mixed_eol = mixed;
            }
        }
    }

    /// Writes document `i` to its file; returns whether it was written.
    pub fn save_doc(&mut self, app: &mut App, i: usize) -> bool {
        self.save_doc_with(app, i, SaveMode::OfferOtherName, false)
            .is_ok()
    }

    /// [`Ide::save_doc`] without any dialog, for a save the user did not ask for: what needs an
    /// answer, or cannot be written, is not saved.  The error says why.
    pub fn save_doc_quietly(&mut self, app: &mut App, i: usize) -> Result<(), String> {
        self.save_doc_with(app, i, SaveMode::Quiet, false)
    }

    fn save_doc_with(
        &mut self,
        app: &mut App,
        i: usize,
        mode: SaveMode,
        new_path: bool,
    ) -> Result<(), String> {
        let quiet = mode == SaveMode::Quiet;
        let refused = || Err(String::new());
        let src = self.file_tab(i);
        let path = self.docs[i].path.clone();
        let tabs = self.doc_tabs_of(&path);
        let name = self.docs[i].name();
        let ask = |app: &mut App, text: &str, three: bool| {
            let buttons = if three {
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel])
            } else {
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])
            };
            app.message_dlg("Final Forge", text, MsgDlgType::Warning, buttons)
        };
        // Another program changed the file since it was read here and nobody noticed yet
        // (outside the watched folder, no watcher, a dialog in the way): do not overwrite it blindly.
        if !new_path
            && tabs
                .iter()
                .any(|&j| self.docs[j].disk_bar.is_some() && !self.docs[j].deleted)
        {
            let why = format!(
                "{} changed on disk. Choose Reload, Keep Mine or Compare before saving.",
                path.display()
            );
            if !quiet {
                self.set_status(app, why.clone());
            }
            return Err(why);
        }
        if !self.docs[i].deleted
            && let (Some(now), Some(was)) = (stamp_of(&path), self.docs[i].stamp)
            && now != was
        {
            let here = app[self.docs[i].editor].text();
            if read_text(&path).is_ok_and(|(t, _)| t == here) {
                for j in &tabs {
                    self.docs[*j].stamp = Some(now);
                }
            } else {
                let text = format!(
                    "{name} was changed on disk by another program since it was opened here.\n\nYes: overwrite the file with the text here.\nNo: keep the file on disk and show the changed-on-disk bar (Reload, Keep Mine, Compare).\nCancel: do nothing."
                );
                match if quiet {
                    ModalResult::No
                } else {
                    ask(app, &text, true)
                } {
                    ModalResult::Yes => {}
                    ModalResult::No => {
                        for j in &tabs {
                            self.docs[*j].stamp = Some(now);
                        }
                        self.show_disk_bar(app, i, false);
                        return Err(format!(
                            "{name} changed on disk. Choose Reload, Keep Mine or Compare."
                        ));
                    }
                    _ => return refused(),
                }
            }
        }
        // Mixed line ends are written as one kind: say so once.
        if self.docs[src].mixed_eol {
            if quiet {
                return Err(format!("{name} mixes line ends. Save it to choose."));
            }
            let label = self.docs[src].format.eol.label();
            let text =
                format!("{name} mixes line ends. Saving writes every line with {label}. Save?");
            if ask(app, &text, false) != ModalResult::Yes {
                return refused();
            }
            for j in &tabs {
                self.docs[*j].mixed_eol = false;
            }
        }
        let was_lossy = self.docs[src].lossy;
        if was_lossy {
            if quiet {
                return Err(format!(
                    "{name} has bytes that are not valid in its encoding. Save it to choose."
                ));
            }
            let text = format!(
                "{name} has bytes that are not valid {}: they are shown as replacement characters, and saving writes those instead of the original bytes. Save anyway?",
                self.docs[src].format.encoding_label()
            );
            if ask(app, &text, false) != ModalResult::Yes {
                return refused();
            }
            for j in &tabs {
                self.docs[*j].lossy = false;
            }
        }
        let set_lossy = |ide: &mut Ide, on: bool| {
            if on {
                for j in &tabs {
                    if let Some(d) = ide.docs.get_mut(*j) {
                        d.lossy = true;
                    }
                }
            }
        };
        self.before_save(app, i);
        let text = app[self.docs[i].editor].text();
        let mut format = self.docs[src].format;
        // A legacy encoding writes what it cannot hold as `&#NNNN;`: the user chooses.
        if let Some(c) = textfile::unencodable(&text, &format) {
            if quiet {
                return Err(format!(
                    "{name} is saved as {}, which cannot hold \u{201C}{c}\u{201D}. Save it to choose.",
                    format.encoding_label()
                ));
            }
            let msg = format!(
                "{name} is saved as {}, which cannot hold \u{201C}{c}\u{201D} (and maybe other characters).\n\nYes: save as UTF-8 instead.\nNo: save anyway (these characters are written as &#...; escapes).\nCancel: do not save.",
                format.encoding_label()
            );
            match ask(app, &msg, true) {
                ModalResult::Yes => {
                    format.encoding = encoding_rs::UTF_8;
                    format.bom = false;
                    for j in &tabs {
                        self.docs[*j].format = format;
                    }
                }
                ModalResult::No => {}
                _ => {
                    set_lossy(self, was_lossy);
                    return refused();
                }
            }
        }
        let bytes = textfile::encode(&text, &format);
        match ccl::fsutil::write_atomic(&path, bytes) {
            Ok(()) => {
                self.docs[i].stamp = stamp_of(&path);
                self.docs[i].deleted = false;
                self.hide_disk_bar(app, i);
                let editor = self.docs[i].editor;
                app[editor].set_modified(false);
                self.update_doc_caption(app, i);
                for j in self.doc_tabs_of(&path).into_iter().filter(|j| *j != i) {
                    self.hide_disk_bar(app, j);
                    let e = self.docs[j].editor;
                    app[e].set_modified(false);
                    self.docs[j].stamp = stamp_of(&path);
                    self.docs[j].deleted = false;
                    self.update_doc_caption(app, j);
                }
                self.doc_saved(app, i);
                self.features_doc_saved(app, i);
                self.set_status(app, format!("Saved {}.", path.display()));
                Ok(())
            }
            Err(e) => {
                // Not written: the file still holds the original bytes, so the warning stays for the next save.
                set_lossy(self, was_lossy);
                let failed = format!("Could not save {}: {e}", path.display());
                if quiet {
                    return Err(failed);
                }
                self.set_status(app, failed.clone());
                if mode == SaveMode::OfferOtherName {
                    let why = if e.kind() == std::io::ErrorKind::PermissionDenied {
                        format!(
                            "{} is read-only or in use by another program.\n\n{e}",
                            path.display()
                        )
                    } else {
                        format!("Could not save {}:\n\n{e}", path.display())
                    };
                    let r = app.message_dlg(
                        "Final Forge",
                        &format!("{why}\n\nSave it under another name?"),
                        MsgDlgType::Error,
                        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                    );
                    if r == ModalResult::Yes && self.save_doc_as(app, i) {
                        return Ok(());
                    }
                } else {
                    app.message_dlg(
                        "Final Forge",
                        &format!("Could not save {}:\n\n{e}", path.display()),
                        MsgDlgType::Error,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                }
                Err(failed)
            }
        }
    }

    /// File > Save As with a code tab in front: writes the text of tab `i` to a file of the user's
    /// choice, and the tab (with the other tabs of the file) follows it.  Returns whether it was
    /// written.
    pub fn save_doc_as(&mut self, app: &mut App, i: usize) -> bool {
        let old = self.docs[i].path.clone();
        let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(self.me()));
        {
            let d = &mut app[dlg].dlg;
            d.title = "Save As".into();
            d.filter = "All files (*.*)|*.*".into();
            d.initial_dir = old
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            d.file_name = self.docs[i].name();
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(new) = chosen.filter(|n| !n.is_empty()).map(PathBuf::from) else {
            return false;
        };
        let new = if new.is_relative() {
            old.parent().map_or(new.clone(), |p| p.join(&new))
        } else {
            new
        };
        if workspace::same_path(&new, &old) {
            return self.save_doc_with(app, i, SaveMode::Ask, false).is_ok();
        }
        if self.doc_index(&new).is_some() {
            app.message_dlg(
                "Final Forge",
                &format!("{} is open in another tab. Close it first.", new.display()),
                MsgDlgType::Error,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return false;
        }
        let tabs = self.doc_tabs_of(&old);
        let first = self.file_tab(i);
        let original: Vec<_> = tabs
            .iter()
            .map(|&k| (self.docs[k].stamp, self.docs[k].deleted))
            .collect();
        let retarget = |ide: &mut Ide, app: &mut App, to: &Path| {
            for k in &tabs {
                ide.doc_closing(app, *k);
            }
            ide.features_doc_closing(app, first);
            for k in &tabs {
                let d = &mut ide.docs[*k];
                d.path = to.to_path_buf();
                d.deleted = false;
                d.stamp = None;
                let (page, editor) = (d.page, d.editor);
                app[page].set_caption(ide.docs[*k].name());
                ide.refresh_doc_image(app, *k);
                app[editor].set_language(language_for(to));
                app[editor].set_highlighter(crate::lang::custom_highlighter(to));
            }
        };
        let reopen = |ide: &mut Ide, app: &mut App| {
            for k in &tabs {
                ide.doc_opened(app, *k);
            }
            ide.features_doc_opened(app, first);
            for k in &tabs {
                ide.update_doc_caption(app, *k);
            }
        };
        retarget(self, app, &new);
        // A file that is there already is the user's to overwrite (the dialog asked); it is not "changed on disk".
        self.docs[i].stamp = stamp_of(&new);
        if self.save_doc_with(app, i, SaveMode::Ask, true).is_ok() {
            reopen(self, app);
            self.refresh_explorer_soon(app);
            true
        } else {
            retarget(self, app, &old);
            for (k, (stamp, deleted)) in tabs.iter().zip(original) {
                self.docs[*k].stamp = stamp;
                self.docs[*k].deleted = deleted;
            }
            reopen(self, app);
            false
        }
    }

    /// Saves every modified document; returns whether all were written.
    pub fn save_modified_docs(&mut self, app: &mut App) -> bool {
        let mut paths = Vec::new();
        for doc in &self.docs {
            if app[doc.editor].modified() && !paths.contains(&doc.path) {
                paths.push(doc.path.clone());
            }
        }
        let mut failed = Vec::new();
        for path in paths {
            if !self.flush_doc(app, &path) {
                failed.push(path.display().to_string());
            }
        }
        if failed.is_empty() {
            true
        } else {
            self.set_status_as(
                app,
                notifications::Severity::Warning,
                "Save",
                None,
                format!(
                    "Could not save changes to {}. Resolve any disk conflict and retry.",
                    failed.join(", ")
                ),
            );
            false
        }
    }

    /// Closes document `i`, asking first when it has unsaved changes.
    /// Returns whether it was closed.
    pub fn close_doc(&mut self, app: &mut App, i: usize, ask: bool) -> bool {
        // The file stays open in another group: only this tab goes, and nothing is lost.
        let others: Vec<usize> = self
            .doc_tabs_of(&self.docs[i].path)
            .into_iter()
            .filter(|j| *j != i)
            .collect();
        if ask && others.is_empty() {
            let path = self.docs[i].path.clone();
            if !self.features_let_close(app, std::slice::from_ref(&path)) {
                return false;
            }
        }
        if ask && others.is_empty() && app[self.docs[i].editor].modified() {
            let name = self.docs[i].name();
            match app.message_dlg(
                "Final Forge",
                &format!("Save changes to {name}?"),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            ) {
                ModalResult::Yes => {
                    if !self.save_doc(app, i) {
                        return false;
                    }
                }
                ModalResult::No => {}
                _ => return false,
            }
        }
        if others.is_empty() {
            self.features_doc_closing(app, i);
            self.doc_closing(app, i);
        } else if !self.docs[i].view {
            // The first tab goes: the next one is the file's tab for the language server and the features.
            let heir = others[0];
            self.docs[heir].view = false;
        }
        let pages = self.doc_group(app, i).or(self.editor_pages);
        let doc = self.docs.remove(i);
        // The neighbor to the left takes over, as in VS Code.
        let next = pages.and_then(|p| {
            // Hidden pages (the form's, after Close Project or while a file is opened alone) are not
            // neighbors: closing the last tab leaves the empty area, not the form's text.
            let all: Vec<ComponentId> = app[p]
                .pages(app)
                .into_iter()
                .filter(|id| {
                    *id == doc.page.id() || app.get::<TabSheet>(*id).is_none_or(|t| t.tab_visible())
                })
                .collect();
            let at = all.iter().position(|id| *id == doc.page.id())?;
            all.get(at.saturating_sub(1))
                .copied()
                .filter(|id| *id != doc.page.id())
                .or_else(|| all.get(at + 1).copied())
        });
        app.destroy(doc.page);
        if let Some(pc) = pages.filter(|g| app.exists(g.id())) {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
        }
        if let Some(pc) = pages {
            self.remove_group_if_empty(app, pc);
        }
        self.editor_page_changed(app);
        // The last tab of a project with no form: an empty area, not the form's hidden pages (a
        // page control shows its first page when none is chosen).
        self.sync_empty_states(app);
        if self.form_closed && self.docs.is_empty() {
            let key = self.shortcut_of(IdeCommand::QuickOpen);
            let how = if key.key.is_some() {
                format!("press {key} to go to a file")
            } else {
                "use Search > Go to File".to_string()
            };
            self.set_status(
                app,
                format!("No file is open: double-click one in the Projects tree, or {how}."),
            );
        }
        true
    }

    /// Asks once about the unsaved documents among `paths` (Yes saves them,
    /// No discards, Cancel stops); returns whether the closing may go on.
    pub fn confirm_close_paths(&mut self, app: &mut App, paths: &[PathBuf]) -> bool {
        if !self.features_let_close(app, paths) {
            return false;
        }
        let mut names: Vec<String> = Vec::new();
        let mut dirty: Vec<PathBuf> = Vec::new();
        for d in &self.docs {
            if !d.view
                && paths.contains(&d.path)
                && app[d.editor].modified()
                && !dirty.contains(&d.path)
            {
                dirty.push(d.path.clone());
                names.push(d.name());
            }
        }
        if dirty.is_empty() {
            return true;
        }
        let text = format!("Save changes to {}?", modified_list(&names));
        match app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        ) {
            ModalResult::Yes => {
                for p in &dirty {
                    if let Some(i) = self.docs.iter().position(|d| !d.view && d.path == *p)
                        && !self.save_doc(app, i)
                    {
                        return false;
                    }
                }
                true
            }
            ModalResult::No => true,
            _ => false,
        }
    }

    /// Close All: every code tab (asking once about unsaved changes), then
    /// every other editor page in every group (diagrams, the start page,
    /// the data and SQL tabs...) except the form designer's own two pages.
    /// Returns false when the user canceled.
    pub fn close_all_editors(&mut self, app: &mut App) -> bool {
        let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        if !self.confirm_close_paths(app, &paths) {
            return false;
        }
        while let Some(i) = self.docs.len().checked_sub(1) {
            if !self.close_doc(app, i, false) {
                return false;
            }
        }
        let keep = [
            self.design_page.map(|p| p.id()),
            self.rfm_page.map(|p| p.id()),
        ];
        // Closing a page can change the groups: look again until nothing more goes.
        for _ in 0..64 {
            let mut groups = self.groups_in_order();
            if groups.is_empty()
                && let Some(first) = self.editor_pages
            {
                groups.push(first);
            }
            let mut victims: Vec<ComponentId> = Vec::new();
            for g in groups {
                if app.exists(g.id()) {
                    victims.extend(
                        app[g]
                            .pages(app)
                            .into_iter()
                            .filter(|p| !keep.contains(&Some(*p)) && app.exists(*p)),
                    );
                }
            }
            let mut closed = false;
            for page in victims {
                if app.exists(page) {
                    closed |= self.uml_close_page(app, page)
                        || self.bindings_close_page(app, page)
                        || self.data_diagram_close_page(app, page)
                        || self.features_close_page(app, page);
                }
            }
            if !closed {
                break;
            }
        }
        // The form's Design and text tabs are permanent: they are left showing the form.
        self.show_design_page(app);
        true
    }

    /// Asks about every modified document (closing the IDE); returns
    /// whether it may go on.
    pub fn confirm_close_docs(&mut self, app: &mut App) -> bool {
        let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        if !self.features_let_close(app, &paths) {
            return false;
        }
        let modified: Vec<String> = self
            .docs
            .iter()
            .filter(|d| !d.view && app[d.editor].modified())
            .map(|d| d.name())
            .collect();
        if modified.is_empty() {
            return true;
        }
        let text = format!("Save changes to {}?", modified_list(&modified));
        match app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        ) {
            ModalResult::Yes => self.save_modified_docs(app),
            ModalResult::No => true,
            _ => false,
        }
    }

    /// The code file at `path` is about to be changed on disk by the IDE
    /// (handler stubs): unsaved edits to it are saved first so neither side
    /// loses anything.
    ///
    /// Returns `false` when the document is modified and could not be saved: the caller must then
    /// leave the file alone (rewriting it and calling [`Ide::reload_doc`] would replace the edits).
    pub fn flush_doc(&mut self, app: &mut App, path: &Path) -> bool {
        match self
            .doc_tabs_of(path)
            .into_iter()
            .find(|&i| app[self.docs[i].editor].modified())
        {
            Some(i) => self.save_doc(app, i) && self.doc_index(path).is_some(),
            _ => true,
        }
    }

    /// The IDE changed the code file at `path` on disk: an open document
    /// takes the new text as one undoable edit, keeping its view.
    /// Returns whether it was reloaded.
    pub fn reload_doc(&mut self, app: &mut App, path: &Path) -> bool {
        let Some(i) = self.doc_index(path) else {
            return false;
        };
        let Ok(d) = self.read_as_doc(i) else {
            return false;
        };
        let editor = self.docs[i].editor;
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| replace_text_undoably(ed, app, &d.text));
        app[editor].set_modified(false);
        self.docs[i].format = d.format;
        self.docs[i].lossy = d.lossy;
        self.docs[i].mixed_eol = d.mixed_eol;
        // The file's own format is the base again; EditorConfig's say goes on top.
        self.docs[i].ec.rebase_format(d.format);
        self.ec_apply_doc(app, i);
        self.docs[i].stamp = stamp_of(path);
        self.docs[i].deleted = false;
        for tab in self.doc_tabs_of(path) {
            self.hide_disk_bar(app, tab);
            self.docs[tab].stamp = self.docs[i].stamp;
        }
        self.update_doc_caption(app, i);
        self.doc_edited(app, i);
        self.share_doc_state(i);
        true
    }

    /// Notices documents changed by another program (the fallback of the
    /// folder watch, `disk_watch.rs`, for files outside the project): an
    /// unmodified one reloads, a modified one gets the changed-on-disk bar.
    pub fn watch_docs(&mut self, app: &mut App) {
        for i in (0..self.docs.len()).rev() {
            // The folder watcher reports the files of the project (SHELL-21).
            if self.watcher_covers(&self.docs[i].path) {
                continue;
            }
            let stamp = stamp_of(&self.docs[i].path);
            if stamp.is_none() {
                // Gone (and its folder still there: an unplugged drive is no deletion).
                let path = &self.docs[i].path;
                if self.docs[i].stamp.is_some()
                    && !self.docs[i].deleted
                    && !path.exists()
                    && path.parent().is_some_and(|p| p.is_dir())
                {
                    self.doc_deleted_on_disk(app, i);
                }
                continue;
            }
            if stamp == self.docs[i].stamp {
                continue;
            }
            self.doc_changed_on_disk(app, i);
        }
    }

    // ---- navigation --------------------------------------------------------

    /// Where the caret is, for Back/Forward.
    pub fn current_location(&self, app: &App) -> Option<(PathBuf, TextPos)> {
        let i = self.active_doc(app)?;
        Some((self.docs[i].path.clone(), app[self.docs[i].editor].caret()))
    }

    pub fn push_location(&mut self, loc: (PathBuf, TextPos)) {
        if self.nav_back.last() != Some(&loc) {
            self.nav_back.push(loc);
            if self.nav_back.len() > 100 {
                self.nav_back.remove(0);
            }
        }
        self.nav_forward.clear();
    }

    /// Alt+Left / Alt+Right: back to where a jump came from, and forward
    /// again.
    pub fn navigate(&mut self, app: &mut App, back: bool) {
        let target = if back {
            self.nav_back.pop()
        } else {
            self.nav_forward.pop()
        };
        let Some((path, pos)) = target else { return };
        let here = self.current_location(app);
        // The jump itself is not a new history entry.
        let (mut b, mut f) = (
            std::mem::take(&mut self.nav_back),
            std::mem::take(&mut self.nav_forward),
        );
        let opened = self.open_file(app, &path, Some(pos));
        if opened {
            // The place we left becomes the opposite stack's newest entry.
            if let Some(here) = here {
                if back { f.push(here) } else { b.push(here) }
            }
        } else {
            // The entry is dead: it stays dropped, both stacks keep their other entries.
            self.set_status(
                app,
                format!(
                    "Cannot open {}; removed from navigation history.",
                    path.display()
                ),
            );
        }
        self.nav_back = b;
        self.nav_forward = f;
    }

    // ---- the Projects tree --------------------------------------------------

    /// The project folder the IDE shows: the form's Cargo project, or a
    /// folder opened with File > Open Folder.
    pub fn project_root(&self) -> Option<&Path> {
        self.project_root.as_deref()
    }

    /// Shows `root` in the Projects tree (and starts the language server
    /// for it).
    pub fn set_project_root(&mut self, app: &mut App, root: Option<PathBuf>) {
        if root.as_deref().map(normalize) == self.project_root.as_deref().map(normalize) {
            return;
        }
        self.nav_back.clear();
        self.nav_forward.clear();
        let _busy = crate::perf::busy("set_project_root");
        let _span = crate::perf::span("set_project_root");
        // Everything of the old project closes or resets first (project_scope.rs).
        self.project_scope_closed(
            app,
            root.as_deref(),
            super::features::ProjectChange::Switched,
        );
        let old = std::mem::replace(&mut self.project_root, root);
        self.sync_single_workspace();
        self.watch_extra_roots(app);
        self.note_workspace_last(app);
        if let Some(r) = self
            .project_root
            .clone()
            .filter(|r| r.join("Cargo.toml").exists())
        {
            self.remember_project(app, &r);
        }
        self.refresh_explorer_for_open(app);
        self.watch_project_folder(app);
        self.refresh_project_components(app);
        self.show_project_options(app);
        // Restricted Mode: rust-analyzer starts without build scripts and proc macros.
        self.trust_prepare();
        self.apply_live_data(app);
        self.project_changed(app);
        self.features_project_changed(app, old);
    }

    /// The Projects pane shows its "no project" help (Open Folder, New Project, Recent).
    pub fn explorer_hint_shown(&self, app: &App) -> bool {
        self.explorer_empty
            .is_some_and(|p| app.control(p.id()).is_some_and(|c| c.ctl().visible()))
    }

    /// The folders the Projects tree shows: every root of a workspace, else the project.
    pub fn explorer_roots(&self) -> Vec<PathBuf> {
        if self.workspace.is_multi() {
            self.workspace
                .roots
                .iter()
                .map(|r| r.path.clone())
                .collect()
        } else {
            self.project_root.iter().cloned().collect()
        }
    }

    /// Re-reads the project folder into the Projects tree, keeping which
    /// folders are expanded.  The walk happens here, so the tree is current on return.
    pub fn refresh_explorer(&mut self, app: &mut App) {
        if self.explorer.is_none() {
            return;
        }
        // A walk still running is older than this one.
        EXPLORER_WALK.with(|w| w.borrow_mut().generation += 1);
        let roots = self.explorer_roots();
        let walk = walk_roots(&roots);
        self.apply_explorer_walk(app, walk);
    }

    /// The refresh of a project or folder that was just opened: the walk runs on a worker thread and is
    /// waited for a moment, so a small project's tree is there on return (as `refresh_explorer` does it),
    /// while a large one or a network share leaves the window free and the tree is filled in by
    /// [`explorer_walk_idle`](Self::explorer_walk_idle) (SHELL-18).
    pub fn refresh_explorer_for_open(&mut self, app: &mut App) {
        if self.explorer.is_none() {
            return;
        }
        let roots = self.explorer_roots();
        let pre = PREWALKED.with(|p| p.borrow_mut().take());
        let (tx, rx) = std::sync::mpsc::channel();
        let walked = roots.clone();
        let spawned = std::thread::Builder::new()
            .name("explorer-walk".into())
            .spawn(move || {
                let _ = tx.send(walk_roots_with(&walked, pre));
            });
        if spawned.is_err() {
            self.refresh_explorer(app);
            return;
        }
        // Older walks are out of date now.
        let generation = EXPLORER_WALK.with(|w| {
            let mut w = w.borrow_mut();
            w.generation += 1;
            w.running = None;
            w.rerun = false;
            w.generation
        });
        match rx.recv_timeout(OPEN_WALK_WAIT) {
            Ok(walk) => self.apply_explorer_walk(app, walk),
            Err(_) => {
                // Still walking: the old project's entries must not stay on show.
                if let Some(tv) = self.explorer {
                    app[tv].items_mut().clear();
                }
                self.explorer_entries.clear();
                if let Some(empty) = self.explorer_empty {
                    app[empty].ctl.set_visible(self.project_root.is_none());
                }
                EXPLORER_WALK.with(|w| w.borrow_mut().running = Some((rx, roots, generation)));
            }
        }
    }

    /// Like [`refresh_explorer`](Self::refresh_explorer), but the walk of the folders runs on a worker thread
    /// and the tree is filled in when it is done ([`explorer_walk_idle`](Self::explorer_walk_idle)).  A burst of
    /// calls while a walk runs makes one more walk after it.
    pub fn refresh_explorer_soon(&mut self, app: &mut App) {
        if let Some(empty) = self.explorer_empty {
            app[empty].ctl.set_visible(self.project_root.is_none());
        }
        if self.explorer.is_none() {
            return;
        }
        let roots = self.explorer_roots();
        EXPLORER_WALK.with(|w| {
            let mut w = w.borrow_mut();
            if w.running.is_some() {
                w.rerun = true;
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let walked = roots.clone();
            let spawned = std::thread::Builder::new()
                .name("explorer-walk".into())
                .spawn(move || {
                    let _ = tx.send(walk_roots(&walked));
                });
            if spawned.is_ok() {
                let generation = w.generation;
                w.running = Some((rx, roots, generation));
            }
        });
    }

    /// Called on every idle tick: takes in a finished walk of the project folders.
    pub fn explorer_walk_idle(&mut self, app: &mut App) {
        use std::sync::mpsc::TryRecvError;
        let done = EXPLORER_WALK.with(|w| {
            let mut w = w.borrow_mut();
            let r = w
                .running
                .as_ref()
                .map(|(rx, roots, g)| (rx.try_recv(), roots.clone(), *g));
            match r {
                None | Some((Err(TryRecvError::Empty), ..)) => None,
                Some((Err(TryRecvError::Disconnected), ..)) => {
                    w.running = None;
                    None
                }
                Some((Ok(walk), roots, g)) => {
                    w.running = None;
                    Some((walk, roots, g == w.generation))
                }
            }
        });
        let Some((walk, roots, fresh)) = done else {
            return;
        };
        let rerun = EXPLORER_WALK.with(|w| std::mem::take(&mut w.borrow_mut().rerun));
        if fresh && roots == self.explorer_roots() {
            self.apply_explorer_walk(app, walk);
        } else if !fresh {
            // A synchronous refresh has shown newer state already.
        } else {
            self.refresh_explorer_soon(app);
            return;
        }
        if rerun {
            self.refresh_explorer_soon(app);
        }
    }

    /// Fills the Projects tree from a walk of the project folders.
    pub fn apply_explorer_walk(&mut self, app: &mut App, walk: ExplorerWalk) {
        let Some(tv) = self.explorer else { return };
        if let Some(empty) = self.explorer_empty {
            app[empty].ctl.set_visible(self.project_root.is_none());
        }
        let _busy = crate::perf::busy("refresh_explorer");
        let _span = crate::perf::span("refresh_explorer");
        // One pass over the nodes (looking each entry's node up by its data is a search of the tree each time).
        let expanded: std::collections::HashSet<PathBuf> = {
            let t = &app[tv];
            t.items()
                .iter_depth_first()
                .filter_map(|(id, _)| t.items().get(id))
                .filter(|n| n.expanded && n.data < ROOT_NODE_BASE)
                .filter_map(|n| self.explorer_entries.get(n.data as usize))
                .filter(|e| e.is_dir)
                .map(|e| e.path.clone())
                .collect()
        };
        // Which root nodes of a workspace are open (a new root starts open).
        let expanded_roots: Vec<bool> = {
            let t = &app[tv];
            let mut v = vec![true; self.workspace.roots.len()];
            for (id, _) in t.items().iter_depth_first() {
                if let Some(n) = t.items().get(id)
                    && n.data >= ROOT_NODE_BASE
                    && n.data != u64::MAX
                    && let Some(slot) = v.get_mut((n.data - ROOT_NODE_BASE) as usize)
                {
                    *slot = n.expanded;
                }
            }
            v
        };
        let multi = self.workspace.is_multi();
        let roots: Vec<PathBuf> = self.explorer_roots();
        let ExplorerWalk { entries, sections } = walk;
        let mut glyphs: std::collections::HashMap<&'static str, i32> =
            std::collections::HashMap::new();
        // A workspace's root nodes show their language's glyph.
        let root_langs: Vec<Option<&'static str>> = if multi {
            roots
                .iter()
                .map(|r| crate::lang::of_project(r).map(|l| l.id()))
                .collect()
        } else {
            Vec::new()
        };
        let wanted: Vec<&'static str> = sections
            .iter()
            .flat_map(|s| s.3.iter().flat_map(|(_, l)| l.iter().copied().take(1)))
            .chain(root_langs.iter().flatten().copied())
            .collect();
        if !wanted.is_empty()
            && let Some(il) = app[tv].images
        {
            ccl::icons::register_all();
            if let Some(il) = app.get_mut::<ImageList>(il) {
                for l in wanted {
                    let g = crate::lang::project_langs::glyph(l);
                    let found = il.index_of_name(g);
                    let i = if found >= 0 {
                        found
                    } else {
                        il.add_icon_name(g)
                    };
                    glyphs.insert(l, i);
                }
            }
        }
        use ccl::filekind::{FileKind, kind_of};
        let images = &self.explorer_images;
        let image_of = |k: FileKind| images[k as usize];
        let forms: std::collections::HashSet<&std::path::Path> = entries
            .iter()
            .filter(|e| !e.is_dir && kind_of(&e.name, false, false) == FileKind::Form)
            .map(|e| e.path.as_path())
            .collect();
        let t = &mut app[tv];
        let top = t.top_index();
        t.items_mut().clear();
        for (k, (root, start, len, components)) in sections.iter().enumerate() {
            let mut parents: Vec<NodeId> = Vec::new();
            {
                let (label, data, image) = if multi {
                    let r = &self.workspace.roots[k];
                    let label = if r.is_missing() {
                        format!("{} (missing)", r.display_name())
                    } else {
                        r.display_name()
                    };
                    (
                        label,
                        ROOT_NODE_BASE + k as u64,
                        root_langs[k]
                            .and_then(|l| glyphs.get(l))
                            .copied()
                            .filter(|i| *i >= 0)
                            .unwrap_or(image_of(FileKind::Folder)),
                    )
                } else {
                    (
                        root.file_name()
                            .map(|n| n.to_string_lossy().to_uppercase())
                            .unwrap_or_default(),
                        u64::MAX,
                        image_of(FileKind::Folder),
                    )
                };
                let n = t.items_mut().add(None, label);
                if let Some(node) = t.items_mut().get_mut(n) {
                    node.image_index = image;
                    node.selected_index = image;
                    node.data = data;
                    node.expanded = !multi || expanded_roots.get(k).copied().unwrap_or(true);
                }
                parents.push(n);
            }
            for (j, e) in entries[*start..start + len].iter().enumerate() {
                let i = start + j;
                parents.truncate(e.depth + 1);
                let component = if e.depth == 0 && e.is_dir {
                    components.iter().find(|(n, _)| *n == e.name)
                } else {
                    None
                };
                let label = match component {
                    Some((n, langs)) => format!(
                        "{n}  \u{00B7}  {}",
                        langs
                            .iter()
                            .map(|l| crate::lang::project_langs::display_name(l))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    ),
                    None => e.name.clone(),
                };
                let n = t.items_mut().add(parents.last().copied(), label);
                let kind = match e.path.extension().and_then(|x| x.to_str()) {
                    _ if e.path.is_symlink() => FileKind::Symlink,
                    Some("rs") if forms.contains(e.path.with_extension("rfm").as_path()) => {
                        FileKind::FormCode
                    }
                    _ => kind_of(&e.name, e.is_dir, false),
                };
                let image = component
                    .and_then(|(_, l)| l.first())
                    .and_then(|l| glyphs.get(l))
                    .copied()
                    .filter(|i| *i >= 0)
                    .unwrap_or_else(|| image_of(kind));
                let open_image = if kind == FileKind::Folder {
                    image_of(FileKind::FolderOpen)
                } else {
                    image
                };
                if let Some(node) = t.items_mut().get_mut(n) {
                    node.image_index = image;
                    node.selected_index = open_image;
                    node.data = i as u64;
                    // `src` starts open, like a fresh VS Code window.
                    node.expanded = e.is_dir
                        && (expanded.contains(&e.path) || (e.depth == 0 && e.name == "src"));
                }
                if e.is_dir {
                    parents.push(n);
                }
            }
        }
        // Takes in the new nodes (after a clear the tree shows none until
        // something does), keeping the scroll position.
        t.set_top_index(top);
        self.explorer_entries = entries;
        self.decorate_project_tree(app);
    }

    /// Enter or a double click in the Projects tree: open the file.
    pub fn explorer_open(&mut self, app: &mut App) {
        let Some(tv) = self.explorer else { return };
        let data = app[tv]
            .selected()
            .and_then(|n| app[tv].items().get(n))
            .map(|n| n.data);
        let Some(e) = data
            .and_then(|d| self.explorer_entries.get(d as usize))
            .cloned()
        else {
            return;
        };
        if !e.is_dir {
            self.open_file(app, &e.path, None);
        }
    }

    /// A single click in the Projects tree: the file shows in a preview tab.
    pub fn explorer_preview(&mut self, app: &mut App) {
        let Some(tv) = self.explorer else { return };
        let data = app[tv]
            .selected()
            .and_then(|n| app[tv].items().get(n))
            .map(|n| n.data);
        // A click in another root of a workspace makes that root the active one.
        if self.workspace.is_multi()
            && let Some(p) = self.explorer_selection(app).map(|(p, _)| p)
        {
            self.follow_path_into_root(app, &p);
        }
        let Some(e) = data
            .and_then(|d| self.explorer_entries.get(d as usize))
            .cloned()
        else {
            return;
        };
        if !e.is_dir
            && e.path.is_file()
            && !super::rfm_edit::is_rfm(&e.path)
            && !self.features_form_file(&e.path)
            && !crate::designer::uml::diagram::is_diagram_file(&e.path)
        {
            self.open_file_preview(app, &e.path);
        }
    }

    /// The form was loaded or saved: the Projects tree shows its Cargo
    /// project (unless a folder was opened by hand).
    pub fn sync_project_root(&mut self, app: &mut App) {
        if self.folder_opened {
            return;
        }
        let form = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        // The project of the form's language (Cargo.toml, a .nimble, build.zig).
        let root = form.and_then(|f| crate::lang::form_project(Path::new(&f)).map(|(d, _)| d));
        if root.is_some() {
            self.set_project_root(app, root);
        }
    }

    /// File > Open Project (Ctrl+F11): a Cargo project chosen by its
    /// `Cargo.toml`.  It shows in the Projects tree, rust-analyzer starts
    /// on it, and its form opens in the designer (a list to pick from when
    /// it has several); a project without forms opens `src/main.rs`.
    pub fn open_project(&mut self, app: &mut App) {
        let dlg = self.folder_dialog(
            app,
            "open-project",
            "Open Project: choose the project's folder",
        );
        // Where the last project lives, else the home folder (GTK starts on "Recent" with nothing to select otherwise).
        let start = self
            .settings
            .recent_projects
            .first()
            .and_then(|p| p.parent())
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir())
            });
        if let Some(s) = start {
            app[dlg].set_initial_dir(s.to_string_lossy().into_owned());
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(dir) = chosen.filter(|d| !d.is_empty()).map(PathBuf::from) else {
            return;
        };
        // A folder inside a project (its `src`) opens that project.
        match crate::lang::find_project(&dir) {
            Some((project, _)) => {
                self.open_project_dir(app, &project);
            }
            None => self.set_status(
                app,
                format!("{} is not a project (no Cargo.toml, .nimble or build.zig). File > New Items makes one; File > Open Folder shows any folder.", dir.display()),
            ),
        }
    }

    /// Opens the project in `dir` (see [`open_project`](Self::open_project)).
    pub fn open_project_dir(&mut self, app: &mut App, dir: &Path) -> bool {
        let Some(language) = crate::lang::of_project(dir) else {
            self.set_status(
                app,
                format!(
                    "{} holds no project (no Cargo.toml, .nimble or build.zig).",
                    dir.display()
                ),
            );
            return false;
        };
        // Unsaved work of the project being left is asked about once, before anything changes.
        if !self.project_leaving(app, Some(dir)) {
            return false;
        }
        // A project made with Final Forge 0.1.0 uses the library's old name: offered before anything reads its files.
        self.offer_ccl_upgrade(app, dir);
        let same = self
            .project_root
            .as_deref()
            .is_some_and(|r| workspace::same_path(r, dir));
        // CCL where CCL_PATH says, before rust-analyzer reads the manifest.
        // Not while the manifest has unsaved changes in an editor: the disk copy must not change under it.
        let manifest_unsaved = self
            .doc_index(&dir.join("Cargo.toml"))
            .is_some_and(|i| app[self.docs[i].editor].modified());
        if !manifest_unsaved {
            match super::super::codegen::sync_ccl_path(dir, false) {
                Ok(Some((old, new))) => self.set_status(
                    app,
                    format!("Cargo.toml: the CCL path was changed from {old} to {new} (CCL_PATH)."),
                ),
                Ok(None) => {}
                Err(e) => self.set_status(
                    app,
                    format!("Could not update the CCL path in Cargo.toml: {e}"),
                ),
            }
        }
        // A language tour (its lessons hold example forms) opens at its lesson or README: the
        // forms of the lessons open only when the user opens one, never through a picker here.
        let is_tour = crate::lang::tours::load(dir).is_some();
        let forms: Vec<PathBuf> = if is_tour {
            Vec::new()
        } else {
            let files = workspace::project_files(dir);
            let forms = files
                .iter()
                .filter(|f| super::rfm_edit::is_rfm(f) || self.features_form_file(f))
                .cloned()
                .collect();
            // The tree walk that follows starts from this list (SHELL-18).
            PREWALKED.with(|p| *p.borrow_mut() = Some((dir.to_path_buf(), files)));
            forms
        };
        let entry_form = language
            .entry_form(dir)
            .and_then(|e| forms.iter().find(|f| workspace::same_path(f, &e)).cloned());
        let form = match forms.len() {
            0 => None,
            1 => Some(forms[0].clone()),
            // A restored session asks nothing at start-up: its tabs come back next.
            _ if self.restoring_session => Some(forms[0].clone()),
            // The form the program shows first (Craw's entry script) needs no question.
            _ if entry_form.is_some() => entry_form.clone(),
            _ => {
                let names: Vec<String> =
                    forms.iter().map(|f| workspace::relative(dir, f)).collect();
                quick_pick_dialog(
                    app,
                    "Open Project",
                    "Choose the form to design",
                    names,
                    true,
                )
                .map(|i| forms[i].clone())
            }
        };
        if let Some(f) = &form
            && !self.open_file(app, f, None)
        {
            // The switch did not happen: the tabs that were given up stay as they are.
            self.discard_on_switch.clear();
            PREWALKED.with(|p| p.borrow_mut().take());
            return false;
        }
        self.folder_opened = false;
        self.set_project_root(app, Some(dir.to_path_buf()));
        PREWALKED.with(|p| p.borrow_mut().take());
        self.leave_workspace(app);
        if same {
            // The same folder again: what read its files is dropped or read again.
            self.project_scope_closed(app, Some(dir), super::features::ProjectChange::Reloaded);
        }
        self.remember_project(app, dir);
        if form.is_none() {
            // A project without a form has no Design and text tabs (a form with unsaved edits stays).
            self.hide_unused_form(app);
            // The main file: the form units' (main.rs, src/<name>.nim, src/main.zig).
            let main = language
                .form_units()
                .and_then(|u| u.main_file(dir))
                .unwrap_or_else(|| dir.join("src").join("main.rs"));
            if main.exists() {
                self.open_file(app, &main, None);
            } else if is_tour && dir.join("README.md").is_file() {
                self.open_file(app, &dir.join("README.md"), None);
            }
        }
        self.set_status(
            app,
            format!(
                "Opened project {} ({}).",
                super::super::codegen::package_name(dir),
                dir.display()
            ),
        );
        self.show_build_config(app);
        true
    }

    /// The project opened has no form: the Design and text tabs of the blank form go (unless that
    /// form has edits that are not saved).
    pub fn hide_unused_form(&mut self, app: &mut App) {
        if !self
            .with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false)
        {
            self.set_form_shown(app, false);
        }
    }

    /// File > Open Folder: a folder for the Projects tree, Quick Open, Find
    /// in Files and the language server.
    pub fn open_folder(&mut self, app: &mut App) {
        let dlg = self.folder_dialog(app, "open-folder", "Open folder");
        let chosen = app
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(dir) = chosen.filter(|d| !d.is_empty()) else {
            return;
        };
        self.open_folder_dir(app, Path::new(&dir));
    }

    /// Opens `dir` as a folder for the Projects tree (what File > Open Folder does with the folder
    /// chosen); unsaved work of the project being left is asked about first.
    pub fn open_folder_dir(&mut self, app: &mut App, dir: &Path) -> bool {
        if !self.project_leaving(app, Some(dir)) {
            return false;
        }
        self.folder_opened = true;
        self.set_project_root(app, Some(dir.to_path_buf()));
        self.leave_workspace(app);
        self.hide_unused_form(app);
        self.set_status(app, format!("Opened folder {}.", dir.display()));
        true
    }

    // ---- quick open, go to line, find in files -------------------------------

    /// Ctrl+P: a file of the project by fuzzy name.
    pub fn quick_open(&mut self, app: &mut App) {
        let Some(root) = self.project_root.clone() else {
            self.set_status(
                app,
                "Quick Open needs a project folder (File > Open Folder, or a form in a project).",
            );
            return;
        };
        // The list kept since the project opened (or last changed): no walk of the whole project here.
        let _busy = crate::perf::busy("quick_open");
        let files = crate::perf::index::files(&root);
        let names: Vec<String> = files
            .iter()
            .map(|f| workspace::relative(&root, f))
            .collect();
        if let Some(i) =
            quick_pick_dialog(app, "Go to File", "Type a file name (fuzzy)", names, true)
        {
            self.open_file(app, &files[i], None);
        }
    }

    /// Ctrl+G: a line (and optionally `line:column`) of the active file.
    pub fn goto_line(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            self.set_status(app, "Go to Line works in a code tab.");
            return;
        };
        let (count, at) = (app[editor].line_count(), app[editor].caret());
        let prompt = format!("Line (1-{count}), or line:column");
        let Some(text) = input_dialog(app, "Go to Line", &prompt, &(at.line + 1).to_string())
        else {
            return;
        };
        let mut parts = text.trim().splitn(2, [':', ',']);
        let line = parts.next().and_then(|l| l.trim().parse::<usize>().ok());
        let col = parts
            .next()
            .and_then(|c| c.trim().parse::<usize>().ok())
            .unwrap_or(1);
        if let Some(line) = line {
            let from = self.current_location(app);
            app[editor].goto(TextPos::new(
                line.clamp(1, count.max(1)) - 1,
                col.max(1) - 1,
            ));
            if let Some(f) = from {
                self.push_location(f);
            }
        }
    }

    /// Shift+Ctrl+F: searches the project on a worker thread; the hits go
    /// to the Search Results pane (Replace All changes them after asking).
    pub fn find_in_files(&mut self, app: &mut App) {
        let Some(root) = self.project_root.clone() else {
            self.set_status(app, "Find in Files needs a project folder (File > Open Folder, or a form in a project).");
            return;
        };
        let initial = self
            .active_editor(app)
            .map(|e| app[e].selected_text())
            .filter(|t| !t.is_empty() && !t.contains('\n'))
            .unwrap_or_else(|| self.last_search.clone());
        let start = FindRequest {
            query: initial,
            replace: self
                .feature_setting("find.replace")
                .unwrap_or_default()
                .to_string(),
            opts: self.last_find_options,
            include: self
                .feature_setting("find.include")
                .unwrap_or_default()
                .to_string(),
            exclude: self
                .feature_setting("find.exclude")
                .unwrap_or_default()
                .to_string(),
            replace_all: false,
        };
        let Some(req) = find_dialog(app, &start) else {
            return;
        };
        if req.query.is_empty() {
            return;
        }
        self.last_search = req.query.clone();
        self.last_find_options = req.opts;
        for (k, v) in [
            ("find.replace", &req.replace),
            ("find.include", &req.include),
            ("find.exclude", &req.exclude),
        ] {
            self.settings.features.set(k, v.clone());
        }
        self.save_settings(app);
        self.search_project(app, root, req);
    }

    /// Searches the project for `req` on a worker thread.
    pub fn search_project(&mut self, app: &mut App, root: PathBuf, req: FindRequest) {
        let re = match workspace::search_regex(&req.query, req.opts) {
            Ok(r) => r,
            Err(e) => {
                self.set_status(app, format!("Bad regular expression: {e}"));
                return;
            }
        };
        let filter = match workspace::FileFilter::new(&req.include, &req.exclude) {
            Ok(f) => f,
            Err(e) => {
                self.set_status(app, format!("Bad file pattern: {e}"));
                return;
            }
        };
        // Open documents are searched as they are in the editor.
        let open: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        self.set_status(
            app,
            format!("Searching {} for \"{}\"...", root.display(), req.query),
        );
        let sender = app.sender();
        let me = self.me();
        std::thread::spawn(move || {
            let lookup = |p: &Path| {
                open.iter()
                    .find(|(q, _)| workspace::same_path(q, p))
                    .map(|(_, t)| t.clone())
            };
            let hits = workspace::find_in_files_in(&root, &re, FIND_IN_FILES_CAP, &lookup, &filter);
            sender.queue(move |app| {
                // While the IDE shows a modal dialog it is taken out and would miss the result:
                // wait until it is back (SHELL-14).
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.show_search_results(app, &req.query, &root, hits.clone());
                        if req.replace_all {
                            ide.replace_in_files_now(app, &root, &req, &hits);
                        }
                    });
                });
            });
        });
    }

    /// Replace All of Find in Files: asks, then changes the open files in
    /// their editors (one undo step each) and the others on disk.
    pub fn replace_in_files_now(
        &mut self,
        app: &mut App,
        root: &Path,
        req: &FindRequest,
        hits: &[SearchHit],
    ) {
        if hits.is_empty() {
            self.set_status(app, "Nothing to replace.");
            return;
        }
        let mut files: Vec<&Path> = hits.iter().map(|h| h.path.as_path()).collect();
        files.dedup();
        let open_here = files.iter().filter(|p| self.doc_index(p).is_some()).count();
        let mut text = format!(
            "Replace {} match(es) in {} file(s) with \u{201C}{}\u{201D}?\n\n{} of them are open in editors (Ctrl+Z undoes the change there); the others are written to disk. Search: Undo the Last Replace All takes it back in the files not changed since.",
            hits.len(),
            files.len(),
            req.replace,
            open_here
        );
        // The search lists at most this many matches; only the listed files are changed.
        if hits.len() >= FIND_IN_FILES_CAP {
            text.push_str(&format!(
                "\n\nThe search stopped at {FIND_IN_FILES_CAP} matches; only the files listed are changed. Narrow the search to replace the rest."
            ));
        }
        if app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) != ModalResult::Yes
        {
            return;
        }
        let Ok(re) = workspace::search_regex(&req.query, req.opts) else {
            return;
        };
        let Ok(filter) = workspace::FileFilter::new(&req.include, &req.exclude) else {
            return;
        };
        let mut total = 0;
        let mut touched = 0;
        let mut replaced: Vec<Replaced> = Vec::new();
        // The open ones: the editor's own replace (one undo step).
        let so = ccl::extra::SearchOptions {
            match_case: req.opts.match_case,
            whole_word: req.opts.whole_word,
            regex: req.opts.regex,
            preserve_case: req.opts.preserve_case,
        };
        for doc in &self.docs {
            // A second tab of a file gets the change through the first one (`sync_views`).
            if doc.view || !files.iter().any(|f| workspace::same_path(f, &doc.path)) {
                continue;
            }
            let editor = doc.editor;
            let n = app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
                let _ = ed.set_search(&req.query, so);
                let n = ed.replace_all(app, &req.replace);
                ed.clear_search();
                n
            });
            if let Some(n) = n.filter(|n| *n > 0) {
                total += n;
                touched += 1;
                replaced.push(Replaced::in_editor(app, &doc.path, editor));
            }
        }
        // The rest: on disk, in their own encodings, on a worker (a big project must not freeze
        // the window, SHELL-13).
        let open: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        let listed: Vec<PathBuf> = files.iter().map(|f| f.to_path_buf()).collect();
        let (root, replacement, opts) = (root.to_path_buf(), req.replace.clone(), req.opts);
        self.set_status(app, "Replacing...");
        let sender = app.sender();
        let me = self.me();
        let keeper = features::history::Keeper::new(self);
        std::thread::spawn(move || {
            let wanted = |p: &Path| {
                let is = |f: &PathBuf| workspace::same_path(f, p);
                listed.iter().any(is) && !open.iter().any(is)
            };
            let mut on_disk = Vec::new();
            let outcome = workspace::replace_in_files(
                &root,
                &re,
                &replacement,
                opts,
                &filter,
                &wanted,
                &mut |p, old, new| on_disk.push(Replaced::on_disk(&keeper, p, old, new)),
            );
            on_disk.retain(|r| outcome.changed.iter().any(|(p, _)| p == r.path()));
            replaced.append(&mut on_disk);
            sender.queue(move |app| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let (mut total, mut touched) = (total, touched);
                        for (_, n) in &outcome.changed {
                            total += n;
                            touched += 1;
                        }
                        let mut status =
                            format!("Replaced {total} occurrence(s) in {touched} file(s).");
                        if !outcome.skipped.is_empty() {
                            for (p, why) in &outcome.skipped {
                                ide.add_message(
                                    app,
                                    format!(
                                        "{}: not changed, {why}",
                                        workspace::relative(&root, p)
                                    ),
                                    None,
                                );
                            }
                            status.push_str(&format!(
                                "; {} file(s) were skipped (see Messages).",
                                outcome.skipped.len()
                            ));
                        }
                        ide.replace_all_done(app, replaced, status);
                    });
                });
            });
        });
    }

    /// Fills the Search Results pane.
    pub fn show_search_results(
        &mut self,
        app: &mut App,
        query: &str,
        root: &Path,
        hits: Vec<SearchHit>,
    ) {
        // The Search Results view (features/searchview.rs) shows lists as a tree of files and matches.
        if self.show_search_view_list(app, query, root, hits.clone()) {
            return;
        }
        let files = {
            let mut f: Vec<&Path> = hits.iter().map(|h| h.path.as_path()).collect();
            f.dedup();
            f.len()
        };
        let mut rows = vec![format!(
            "{} result(s) in {files} file(s) for \"{query}\"",
            hits.len()
        )];
        let mut images = vec![-1];
        let mut targets = vec![None];
        let mut last: Option<PathBuf> = None;
        for h in hits {
            if last.as_ref() != Some(&h.path) {
                rows.push(workspace::relative(root, &h.path));
                images.push(self.name_image(&h.path));
                targets.push(Some((
                    h.path.clone(),
                    TextPos::new(h.line - 1, h.column - 1),
                )));
                last = Some(h.path.clone());
            }
            rows.push(format!("    {}: {}", h.line, h.line_text.trim()));
            images.push(-1);
            targets.push(Some((
                h.path.clone(),
                TextPos::new(h.line - 1, h.column - 1),
            )));
        }
        if let Some(lb) = self.search_results {
            app[lb].items_mut().set_from_vec(rows);
            app[lb].images = self.file_icons;
            app[lb].set_item_images(images);
            app[lb].set_item_index(-1);
            app[lb].set_top_index(0);
        }
        self.search_targets = targets;
        let page = self.search_page;
        self.show_bottom_page(app, page);
        self.set_status(
            app,
            format!(
                "Found \"{query}\" {} time(s).",
                self.search_targets
                    .iter()
                    .flatten()
                    .count()
                    .saturating_sub(files)
            ),
        );
    }

    /// Double click in Search Results (or References): open at the hit.
    pub fn open_search_result(&mut self, app: &mut App, index: i32) {
        let Some(Some((path, pos))) = usize::try_from(index)
            .ok()
            .and_then(|i| self.search_targets.get(i).cloned())
        else {
            return;
        };
        self.open_file(app, &path, Some(pos));
    }

    // ---- editor commands -----------------------------------------------------

    /// Edit menu commands for the active code tab; false when no code tab
    /// is active (the designer handles them).
    pub fn editor_command(&mut self, app: &mut App, cmd: IdeCommand) -> bool {
        let Some(e) = self.active_editor(app) else {
            return false;
        };
        // Through the editor's actions, so a keyboard macro records the menu the way it records the key.
        use ccl::extra::EditorAction as A;
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| match cmd {
            IdeCommand::Undo => {
                ed.run_action(app, &A::Undo);
            }
            IdeCommand::Redo => {
                ed.run_action(app, &A::Redo);
            }
            IdeCommand::Cut => {
                ed.run_action(app, &A::Cut);
            }
            IdeCommand::Copy => {
                ed.run_action(app, &A::Copy);
            }
            IdeCommand::Paste => {
                ed.run_action(app, &A::Paste);
            }
            IdeCommand::SelectAll => {
                ed.run_action(app, &A::SelectAll);
            }
            IdeCommand::Delete => {
                ed.delete_selection(app);
                ccl::extra::code_macros::record_command_key(ed, VirtualKey::DELETE);
            }
            _ => {}
        });
        true
    }

    /// Ctrl+Tab / Shift+Ctrl+Tab: the next or previous editor page.
    pub fn cycle_tabs(&mut self, app: &mut App, forward: bool) {
        if let Some(pc) = self.active_group(app) {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_next_page(app, forward));
            self.editor_page_changed(app);
        }
    }
}

pub fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// The position of char offset `at` in `text`.
pub fn pos_at_offset(text: &str, at: usize) -> TextPos {
    let mut pos = TextPos::default();
    for c in text.chars().take(at) {
        if c == '\n' {
            pos.line += 1;
            pos.col = 0;
        } else {
            pos.col += 1;
        }
    }
    pos
}

/// Puts `text` into `ed` as one undoable edit of only the lines that
/// differ (a handler stub the IDE added can be undone in the editor; a
/// file reloaded from disk keeps its caret, folds and breakpoints where
/// the lines around them did not change).
pub fn replace_text_undoably(ed: &mut CodeEdit, app: &mut App, text: &str) {
    let old = ed.text();
    if old == text {
        return;
    }
    let edits = line_edits(&old, text);
    if !ed.apply_edits_keeping_view(app, &edits) {
        // Overlapping edits cannot happen; the whole text then.
        let all = ccl::extra::TextRange {
            start: TextPos::default(),
            end: pos_at_offset(&old, old.chars().count()),
        };
        ed.apply_edits_keeping_view(app, &[(all, text.to_string())]);
    }
}

/// The edits that turn `old` into `new`, one per changed run of lines.
pub fn line_edits(old: &str, new: &str) -> Vec<(ccl::extra::TextRange, String)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (
        old.split_inclusive('\n').collect(),
        new.split_inclusive('\n').collect(),
    );
    // Where line `n` of `old` starts (the end of the text past the last).
    let start_of = |n: usize| -> TextPos {
        if n < a.len() {
            return TextPos::new(n, 0);
        }
        match a.last() {
            None => TextPos::default(),
            Some(l) if l.ends_with('\n') => TextPos::new(a.len(), 0),
            Some(l) => TextPos::new(a.len() - 1, l.chars().count()),
        }
    };
    crate::vcs::diff::diff_lines(&a, &b)
        .into_iter()
        .map(|h| {
            let range = ccl::extra::TextRange {
                start: start_of(h.old_start),
                end: start_of(h.old_start + h.old_len),
            };
            (range, b[h.new_start..h.new_start + h.new_len].concat())
        })
        .collect()
}

/// A modal list with a filter box (Quick Open, the command palette): the
/// chosen item's index.
pub fn quick_pick_dialog(
    app: &mut App,
    title: &str,
    hint: &str,
    items: Vec<String>,
    paths: bool,
) -> Option<usize> {
    quick_pick_dialog_noted(app, title, hint, "", items, paths)
}

/// [`quick_pick_dialog`] with `note` (what the list is and what picking
/// does) always visible above the filter box: the hint disappears as soon
/// as the box has focus.
pub fn quick_pick_dialog_noted(
    app: &mut App,
    title: &str,
    hint: &str,
    note: &str,
    items: Vec<String>,
    paths: bool,
) -> Option<usize> {
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption(title);
        // A short list (the profiles of a settings file) needs a short window, not 400 px of empty list.
        let note_height = if note.is_empty() { 0 } else { 54 };
        let wanted = 90 + note_height + 22 * items.len() as i32;
        form.set_size(560, wanted.clamp(200, 420));
        form.set_position(Position::MainFormCenter);
        form.set_key_preview(true);
    }
    if !note.is_empty() {
        let l = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
        app[l].set_word_wrap(true);
        app[l].set_show_accel_char(false);
        app[l].ctl.set_align(Align::Top);
        app[l].ctl.set_height(54);
        app[l].set_caption(note);
    }
    let filter = crate::designer::filterbox::filter_box(app, f.id(), f.id(), hint);
    app[filter].ctl.set_align(Align::Top);
    let list = app.create_control::<ListBox>(Some(f.id()), f.id());
    app[list].set_align(Align::Client);
    // A list of paths shows each file's icon.
    let icons = paths.then(|| {
        let il = app.create::<ImageList>(Some(f.id()));
        let images = ccl::filekind::add_images(&mut app[il]);
        app[list].images = Some(il.id());
        images
    });
    let items = std::rc::Rc::new(items);
    let shown = std::rc::Rc::new(std::cell::RefCell::new(
        (0..items.len()).collect::<Vec<usize>>(),
    ));
    let fill = {
        let (items, shown) = (items.clone(), shown.clone());
        move |app: &mut App, query: &str| {
            // Only the rows shown are ranked in full (positions and all): 500 of a 100,000-file list.
            let ranked = workspace::fuzzy_rank_top(query, &items, paths, 500);
            *shown.borrow_mut() = ranked.iter().map(|(i, _)| *i).collect();
            let rows: Vec<String> = ranked
                .iter()
                .take(500)
                .map(|(i, _)| items[*i].clone())
                .collect();
            let lb = &mut app[list];
            if let Some(icons) = &icons {
                lb.set_item_images(
                    rows.iter()
                        .map(|r| {
                            icons[ccl::filekind::file_kind(
                                r.rsplit(['/', '\\']).next().unwrap_or(r),
                            ) as usize]
                        })
                        .collect(),
                );
            }
            lb.items_mut().set_from_vec(rows);
            lb.set_item_index(if lb.count() > 0 { 0 } else { -1 });
            lb.set_top_index(0);
        }
    };
    fill(app, "");
    {
        let fill = std::rc::Rc::new(fill);
        let fill2 = fill.clone();
        app[filter].on_change.set(move |app, sender, _| {
            let text = sender
                .downcast_ref::<ccl::searchbox::SearchBox>()
                .map(|e| e.text())
                .unwrap_or_default();
            let fill = fill2.clone();
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| fill(app, &text));
        });
        let _ = fill;
    }
    // Up/Down/Page keys move in the list while typing; Enter picks, Esc
    // cancels.
    let close = |sender: &mut dyn Component, r: ModalResult| {
        if let Some(form) = sender.downcast_mut::<Form>() {
            form.set_modal_result(r);
        }
    };
    app[f].on_key_down.set(move |app, sender, a| {
        let Some(key) = a.key else { return };
        let delta = match key {
            VirtualKey::UP => -1,
            VirtualKey::DOWN => 1,
            VirtualKey::PRIOR => -10,
            VirtualKey::NEXT => 10,
            VirtualKey::RETURN => {
                a.key = None;
                close(sender, ModalResult::Ok);
                return;
            }
            VirtualKey::ESCAPE => {
                a.key = None;
                close(sender, ModalResult::Cancel);
                return;
            }
            _ => return,
        };
        a.key = None;
        let lb = &mut app[list];
        let n = lb.count() as i32;
        if n > 0 {
            let i = (lb.item_index() + delta).clamp(0, n - 1);
            lb.set_item_index(i);
            if i < lb.top_index() || i >= lb.top_index() + 15 {
                lb.set_top_index((i - 7).max(0));
            }
        }
    });
    app[list]
        .on_dbl_click
        .set(move |app, _, _| app[f].set_modal_result(ModalResult::Ok));
    app.sync();
    app.set_focus(filter.id());
    let r = app.show_modal(f.id());
    let index = app[list].item_index();
    let out = (r == ModalResult::Ok && index >= 0)
        .then(|| shown.borrow().get(index as usize).copied())
        .flatten();
    app.destroy(f);
    out
}

/// The names for the "Save changes to ...?" question: the first five, then a count.
pub fn modified_list(names: &[String]) -> String {
    if names.len() <= 5 {
        return names.join(", ");
    }
    format!("{} and {} more", names[..5].join(", "), names.len() - 5)
}

/// The size of [`input_dialog`] for `prompt` and `initial`: wide enough for
/// the prefilled text (about 7 px a character, up to 860 px), the prompt
/// wrapped to as many 17 px lines as it needs.  `(width, prompt height)`.
pub fn input_dialog_size(prompt: &str, initial: &str) -> (i32, i32) {
    const CHAR_W: i32 = 7;
    let width = (initial.chars().count() as i32 * CHAR_W + 60).clamp(420, 860);
    // A prompt's own line breaks count too.
    let lines: i32 = prompt
        .split('\n')
        .map(|l| ((l.chars().count() as i32 * CHAR_W) / (width - 40) + 1).max(1))
        .sum();
    (width, lines * 17 + 1)
}

/// A one-line input box: the text entered, or `None` when canceled.  The
/// box fits a long prefilled text and a long prompt (see
/// [`input_dialog_size`]).
pub fn input_dialog(app: &mut App, title: &str, prompt: &str, initial: &str) -> Option<String> {
    let (w, label_h) = input_dialog_size(prompt, initial);
    let edit_y = 10 + label_h + 4;
    let buttons_y = edit_y + 32;
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption(title);
        form.set_size(w, buttons_y + 26 + 42);
        form.set_position(Position::MainFormCenter);
    }
    let label = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
    app[label].set_caption(prompt);
    app[label].set_word_wrap(true);
    app[label].set_bounds(12, 10, w - 40, label_h);
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    app[edit].set_text(initial);
    app[edit].set_bounds(12, edit_y, w - 40, 23);
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, w - 188),
        ("Cancel", ModalResult::Cancel, w - 104),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), f.id());
        let btn = &mut app[b];
        btn.set_caption(caption);
        btn.set_modal_result(result);
        btn.set_default(result == ModalResult::Ok);
        btn.set_cancel(result == ModalResult::Cancel);
        btn.set_bounds(x, buttons_y, 76, 26);
    }
    app.sync();
    app.set_focus(edit.id());
    let r = app.show_modal(f.id());
    let out = (r == ModalResult::Ok).then(|| app[edit].text().to_string());
    app.destroy(f);
    out
}

/// What Find in Files asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindRequest {
    pub query: String,
    pub replace: String,
    pub opts: FindOptions,
    /// Comma separated globs: the files to look at and the ones to skip.
    pub include: String,
    pub exclude: String,
    /// Replace every match (the Replace All button) instead of listing them.
    pub replace_all: bool,
}

/// The Find in Files box: the text, what to replace it with, which files,
/// and how to match.  Find lists the matches in Search Results; Replace
/// All changes them (after asking).
pub fn find_dialog(app: &mut App, start: &FindRequest) -> Option<FindRequest> {
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption("Find in Files");
        form.set_size(520, 300);
        form.set_position(Position::MainFormCenter);
    }
    let row = |app: &mut App, y: i32, caption: &str, text: &str, hint: &str| {
        let label = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
        app[label].set_caption(caption);
        app[label].set_bounds(12, y + 3, 124, 18);
        let edit = app.create_control::<Edit>(Some(f.id()), f.id());
        app[edit].set_text(text);
        app[edit].set_text_hint(hint);
        app[edit].set_bounds(140, y, 360, 23);
        edit
    };
    let find = row(app, 12, "Text to &find:", &start.query, "");
    let replace = row(
        app,
        44,
        "Replace &with:",
        &start.replace,
        "(leave empty to only find)",
    );
    let include = row(
        app,
        84,
        "Files to &include:",
        &start.include,
        "e.g. *.rs, src/**",
    );
    let exclude = row(
        app,
        116,
        "Files to e&xclude:",
        &start.exclude,
        "e.g. tests/**, *.md",
    );
    let mut checks = Vec::new();
    for (i, (caption, on)) in [
        ("&Match case", start.opts.match_case),
        ("W&hole word", start.opts.whole_word),
        ("&Regular expression", start.opts.regex),
        ("&Preserve case", start.opts.preserve_case),
    ]
    .into_iter()
    .enumerate()
    {
        let c = app.create_control::<ccl::stdctrls::CheckBox>(Some(f.id()), f.id());
        app[c].set_caption(caption);
        app[c].set_checked(on);
        app[c].set_bounds(12 + i as i32 * 124, 156, 122, 20);
        checks.push(c);
    }
    for (caption, result, x, w) in [
        ("Find", ModalResult::Ok, 232, 84),
        ("Replace All", ModalResult::Yes, 322, 96),
        ("Cancel", ModalResult::Cancel, 424, 76),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), f.id());
        let btn = &mut app[b];
        btn.set_caption(caption);
        btn.set_modal_result(result);
        btn.set_default(result == ModalResult::Ok);
        btn.set_cancel(result == ModalResult::Cancel);
        btn.set_bounds(x, 196, w, 26);
    }
    app.sync();
    app.set_focus(find.id());
    let r = app.show_modal(f.id());
    let out = matches!(r, ModalResult::Ok | ModalResult::Yes).then(|| FindRequest {
        query: app[find].text().to_string(),
        replace: app[replace].text().to_string(),
        opts: FindOptions {
            match_case: app[checks[0]].checked(),
            whole_word: app[checks[1]].checked(),
            regex: app[checks[2]].checked(),
            preserve_case: app[checks[3]].checked(),
        },
        include: app[include].text().to_string(),
        exclude: app[exclude].text().to_string(),
        replace_all: r == ModalResult::Yes,
    });
    app.destroy(f);
    out
}

#[cfg(test)]
mod input_dialog_tests {
    use super::input_dialog_size;

    #[test]
    fn the_input_box_fits_a_long_prefilled_text_and_a_long_prompt() {
        // A short text keeps the usual box, one line of prompt.
        assert_eq!(input_dialog_size("Name:", "x"), (420, 18));
        // The Write Memory box: `0xADDR: ` and 16 hex bytes, about 55 characters,
        // and its two-sentence prompt.
        let text = "0x7FFFFFFFE648: 05 00 00 00 00 00 00 00 80 6D 5B 55 55 55 00 00";
        let prompt = "Bytes to write at the address (hex, 48 65 6C), or a quoted text (\"Hi\\n\"). The program's memory changes at once:";
        let (w, h) = input_dialog_size(prompt, text);
        assert!(
            w >= text.chars().count() as i32 * 7 + 40,
            "the entry (w - 40) holds the text: {w}"
        );
        assert!(w <= 860);
        assert!(h >= 34, "a long prompt wraps to two lines or more: {h}");
        // Very long text stops at the cap.
        assert_eq!(input_dialog_size("x", &"y".repeat(500)).0, 860);
        // A prompt's own line breaks count.
        assert_eq!(input_dialog_size("a\nb\nc", "x").1, 3 * 17 + 1);
    }

    #[test]
    fn modified_list_is_short() {
        assert_eq!(super::modified_list(&["a.rs".to_string()]), "a.rs");
        assert_eq!(
            super::modified_list(&["a".to_string(), "b".to_string()]),
            "a, b"
        );
        let many: Vec<String> = (0..9).map(|i| format!("f{i}")).collect();
        assert_eq!(super::modified_list(&many), "f0, f1, f2, f3, f4 and 4 more");
    }
}

/// The status bar's position text: `Ln 12, Col 5`, then `(3 selected)` and `[2 cursors]` when there are any.
pub fn caret_info(line: usize, col: usize, selected: usize, cursors: usize) -> String {
    let mut t = format!("Ln {line}, Col {col}");
    if selected > 0 {
        t.push_str(&format!(" ({selected} selected)"));
    }
    if cursors > 1 {
        t.push_str(&format!(" [{cursors} cursors]"));
    }
    t
}

#[cfg(test)]
mod caret_info_tests {
    use super::caret_info;
    #[test]
    fn the_position_text_names_selection_and_cursors() {
        assert_eq!(caret_info(12, 5, 0, 1), "Ln 12, Col 5");
        assert_eq!(caret_info(12, 5, 3, 1), "Ln 12, Col 5 (3 selected)");
        assert_eq!(
            caret_info(1, 1, 6, 2),
            "Ln 1, Col 1 (6 selected) [2 cursors]"
        );
    }
}
