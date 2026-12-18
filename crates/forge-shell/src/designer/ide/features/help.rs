//! The Help menu and F1 context help.
//!
//! F1 opens the topic of what has the focus: the selected property or
//! event in the Object Inspector (`components/<Class>.html#<Property>`),
//! the selected component in the designer or the Structure tree, the class
//! selected on the palette, the word at the caret in a code editor (its
//! reference page when it is a CCL class, else a help search), and the
//! guide of any other pane.  The Help menu has the contents, a search, the
//! keyboard reference (made from the live key mappings), the component
//! reference, Getting Started, What's New, a bug report template and the
//! PDF and EPUB manuals, which are made from the installed help when asked
//! for (`crate::discover::manual`).
//!
//! The help is the static HTML site `docs/` builds (`crate::discover::help`
//! finds it: a `help` folder next to the executable in a release, the
//! repository's `docs/out/html` in a development build, which is built on
//! demand when missing).  Pages open in the system's browser.

use super::*;
use crate::discover::help::{self as h, HelpIndex, Topic};
use crate::discover::keyref::{self, KeyRow};
use crate::discover::manual;

pub const CONTEXT: &str = "Help.Context";
pub const CONTENTS: &str = "Help.Contents";
pub const SEARCH: &str = "Help.Search";
pub const KEYS: &str = "Help.KeyboardShortcuts";
pub const REFERENCE: &str = "Help.ComponentReference";
pub const GETTING_STARTED: &str = "Help.GettingStarted";
pub const WHATS_NEW: &str = "Help.WhatsNew";
pub const REBUILD: &str = "Help.Rebuild";
pub const MANUALS: &str = "Help.BuildManuals";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(CONTEXT, "Context &Help")
        .menu("&Help")
        .group(10)
        .key("F1"),
    CommandSpec::new(CONTENTS, "&Contents")
        .menu("&Help")
        .group(10),
    CommandSpec::new(SEARCH, "&Search Help...")
        .menu("&Help")
        .group(10),
    CommandSpec::new(KEYS, "&Keyboard Shortcuts")
        .menu("&Help")
        .group(20),
    CommandSpec::new(REFERENCE, "Component &Reference")
        .menu("&Help")
        .group(20),
    CommandSpec::new(GETTING_STARTED, "&Getting Started")
        .menu("&Help")
        .group(20),
    CommandSpec::new(WHATS_NEW, "&What's New")
        .menu("&Help")
        .group(20),
    CommandSpec::new(MANUALS, "Build &Manuals (PDF, EPUB)...")
        .menu("&Help")
        .group(25),
    CommandSpec::new(REBUILD, "Help: Rebuild the Help"),
];

/// The settings key of a help folder chosen by hand.
const DIR_SETTING: &str = "help.dir";

#[derive(Default)]
pub struct HelpFeature {
    /// The help found (`None`: not looked yet, or none).
    dir: Option<PathBuf>,
    index: HelpIndex,
    /// The last page opened (tests and the status bar).
    pub(super) last_url: Option<String>,
    /// A help build is running.
    building: bool,
    /// What to open when the build ends.
    after_build: Option<Topic>,
    /// A PDF or an EPUB is being made.
    making: bool,
    /// FEATB-16: these jobs are on the Background Tasks list while they run.
    build_task: Option<super::bgtasks::TaskGuard>,
    manuals_task: Option<super::bgtasks::TaskGuard>,
}

impl IdeFeature for HelpFeature {
    fn id(&self) -> &'static str {
        "help"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        // F1 in a dialog (the IDE is busy showing it): the dialog's guide.
        let me = ide.component_id();
        app.events.on_short_cut.add(move |app, a| {
            if a.key != VirtualKey(0x70) || !a.shift.is_empty() {
                return;
            }
            let Some(f) = app.screen.active_form().filter(|f| *f != me) else {
                return;
            };
            let caption = app
                .form(f)
                .map(|x| x.form().caption().to_string())
                .unwrap_or_default();
            a.handled = true;
            open_dialog_help(&caption);
        });
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            CONTEXT => {
                ide.onboarding_mark(app, "help");
                let index = self.index_now(ide);
                let (topic, what) = ide.context_topic(app, &index);
                ide.set_status(app, format!("Help: {what}"));
                self.open(ide, app, topic);
            }
            CONTENTS => self.open(ide, app, Topic::Contents),
            SEARCH => {
                let initial = ide
                    .active_editor(app)
                    .and_then(|e| {
                        app[e]
                            .word_range_at(app[e].caret())
                            .map(|r| app[e].text_in(r))
                    })
                    .unwrap_or_default();
                // The full text of the built help, in a list (onboarding.rs); the browser's search page when there is none.
                if let Some(topic) = ide.pick_help_topic(app, &initial) {
                    // Opened here: this feature is taken out of the IDE while it runs, so going back
                    // through `Ide::open_help_topic` would find it busy and do nothing.
                    self.open(ide, app, topic);
                }
            }
            KEYS => ide.open_keyboard_reference(app),
            REFERENCE => self.open(ide, app, Topic::Page("components".into())),
            GETTING_STARTED => self.open(ide, app, Topic::Page("getting-started".into())),
            WHATS_NEW => self.open(ide, app, Topic::Page("whats-new".into())),
            REBUILD => self.build(ide, app, Some(Topic::Contents)),
            MANUALS => self.make_manuals(ide, app),
            _ => {}
        }
    }
}

impl HelpFeature {
    /// The help folder (looked for once; again after a build).
    fn dir(&mut self, ide: &Ide) -> Option<PathBuf> {
        if self.dir.as_ref().is_none_or(|d| !h::is_help_dir(d)) {
            let configured = ide.feature_setting(DIR_SETTING).map(PathBuf::from);
            let exe = std::env::current_exe().ok();
            let cwd = std::env::current_dir().ok();
            self.dir = h::find_help_dir(configured.as_deref(), exe.as_deref(), cwd.as_deref());
            self.index = self.dir.as_deref().map(HelpIndex::load).unwrap_or_default();
        }
        self.dir.clone()
    }

    fn index_now(&mut self, ide: &Ide) -> HelpIndex {
        self.dir(ide);
        self.index.clone()
    }

    /// Opens `topic` in the browser (building the help first when it is
    /// missing and its sources are at hand).
    pub(super) fn open(&mut self, ide: &mut Ide, app: &mut App, topic: Topic) {
        let Some(dir) = self.dir(ide) else {
            let exe = std::env::current_exe().ok();
            let cwd = std::env::current_dir().ok();
            if h::docs_root(exe.as_deref(), cwd.as_deref()).is_some() {
                let r = app.message_dlg(
                    "Final Forge Help",
                    "The help has not been built yet.\n\nBuild it now? (docs/gen makes the HTML help from the guides and CCL's reflection; it takes about a minute the first time.)",
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                );
                if r == ModalResult::Yes {
                    self.build(ide, app, Some(topic));
                }
            } else {
                app.message_dlg(
                    "Final Forge Help",
                    if cfg!(windows) {
                        "The help is not installed: a release has it in the \"help\" folder next to final-forge. Build it from the sources with scripts\\build-docs.ps1."
                    } else {
                        "The help was not found. It is expected in share/doc/final-forge/html beside the program's bin folder; set the feature setting help.dir to its folder."
                    },
                    MsgDlgType::Information,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
            }
            return;
        };
        // Pages added to the guides after this build open through a search.
        let rel = h::topic_url(&self.index, &topic);
        let (path, rest) = match rel.find(['#', '?']) {
            Some(i) => (&rel[..i], &rel[i..]),
            None => (rel.as_str(), ""),
        };
        let url = format!("{}{rest}", h::file_url(&dir.join(path)));
        self.last_url = Some(url.clone());
        match launch_help(ide, &dir.join(path), &url, !rest.is_empty()) {
            Launch::Opened => {}
            Launch::Skipped => {
                let why = if ide.settings_file.is_none() {
                    "no settings file (scripted run)"
                } else {
                    "FINAL_FORGE_NO_BROWSER is set"
                };
                ide.set_status(app, format!("Help not opened ({why}): {url}"));
                return;
            }
            Launch::Failed(shown) => {
                app.set_clipboard_text(&url);
                app.message_dlg(
                    "Final Forge Help",
                    &format!(
                        "No browser could be opened for the help page \"{rel}\".\n\nOpen this file yourself:\n{shown}\n\nIts address is on the clipboard."
                    ),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                ide.set_status(app, format!("Could not open a browser for {url}"));
                return;
            }
        }
        ide.set_status(app, format!("Opened help: {rel}"));
    }

    /// Builds the help with its generator on a worker thread, then opens
    /// `then`.
    fn build(&mut self, ide: &mut Ide, app: &mut App, then: Option<Topic>) {
        let exe = std::env::current_exe().ok();
        let cwd = std::env::current_dir().ok();
        let Some(root) = h::docs_root(exe.as_deref(), cwd.as_deref()) else {
            ide.set_status(app, "The help's sources (docs/gen) are not here; only a development build can rebuild the help.");
            return;
        };
        if self.building {
            ide.set_status(app, "The help is being built...");
            return;
        }
        self.building = true;
        self.build_task = Some(super::bgtasks::register_uncancellable("Building the help"));
        self.after_build = then;
        let (program, args) = h::build_command(&root);
        let program = if program == "cargo" {
            crate::lang::cargo_program()
        } else {
            PathBuf::from(program)
        };
        ide.add_output(
            app,
            format!(
                "Building the help: {} {}",
                program.display(),
                args.join(" ")
            ),
        );
        ide.set_status(app, "Building the help (docs/gen)...");
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let mut cmd = std::process::Command::new(&program);
            cmd.args(&args).current_dir(&root);
            crate::workflow::hide_console(&mut cmd);
            let out = cmd.output();
            let result = match out {
                Ok(o) if o.status.success() => Ok(()),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr)
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")),
                Err(e) => Err(e.to_string()),
            };
            sender.queue(move |app| {
                with_feature::<HelpFeature, _>(app, me, |f, ide, app| f.built(ide, app, result));
            });
        });
    }

    /// Help > Build Manuals: the IDE's help and the CCL documentation, each as a PDF and an EPUB, made
    /// here (nothing of them is shipped) in the folder the user says, which is then opened.
    fn make_manuals(&mut self, ide: &mut Ide, app: &mut App) {
        if self.making {
            ide.set_status(app, "The manuals are being made...");
            return;
        }
        let Some(help) = self.dir(ide) else {
            app.message_dlg("Final Forge Manuals", "The help is not installed, so there is nothing to make a manual from. A release has it in the \"help\" folder next to final-forge.", MsgDlgType::Information, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
            return;
        };
        // The CCL documentation is the help's `ccl` folder; a help without it makes the IDE's books only.
        let books: Vec<(manual::Book, PathBuf)> = [
            (manual::IDE_BOOK, help.clone()),
            (manual::CCL_BOOK, help.join("ccl")),
        ]
        .into_iter()
        .filter(|(_, d)| h::is_help_dir(d))
        .collect();
        let browser = manual::find_browser();
        if browser.is_none() {
            let r = app.message_dlg(
                "Final Forge Manuals",
                "The PDFs are printed by Microsoft Edge, Google Chrome or Chromium, and none was found, so only the EPUBs can be made.\n\nMake the EPUBs now? (Install one of those browsers for the PDFs; FINAL_FORGE_PDF_BROWSER names a browser by hand.)",
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                return;
            }
        }
        let me = ide.component_id();
        let dlg = ide.folder_dialog(
            app,
            "manuals-output",
            "Build Manuals: choose the folder for the PDF and EPUB files",
        );
        let chosen = app
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(dir) = chosen.filter(|f| !f.is_empty()).map(PathBuf::from) else {
            return;
        };
        self.making = true;
        self.manuals_task = Some(super::bgtasks::register_uncancellable("Making the manuals"));
        ide.add_output(app, format!("Making the manuals in {}", dir.display()));
        ide.set_status(app, "Making the manuals...");
        let sender = app.sender();
        std::thread::spawn(move || {
            let mut made: Vec<Result<PathBuf, String>> = Vec::new();
            for (book, help) in &books {
                let epub = dir.join(format!("{}.epub", book.title));
                made.push(
                    manual::build_epub_of(*book, help, &epub)
                        .map(|_| epub)
                        .map_err(|e| format!("{} (EPUB): {e}", book.title)),
                );
                if let Some(b) = &browser {
                    let pdf = dir.join(format!("{}.pdf", book.title));
                    made.push(
                        manual::build_pdf_of(*book, help, &pdf, b)
                            .map(|()| pdf)
                            .map_err(|e| format!("{} (PDF): {e}", book.title)),
                    );
                }
            }
            sender.queue(move |app| {
                with_feature::<HelpFeature, _>(app, me, |f, ide, app| {
                    f.manuals_made(ide, app, dir, made)
                });
            });
        });
    }

    fn manuals_made(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        dir: PathBuf,
        made: Vec<Result<PathBuf, String>>,
    ) {
        self.making = false;
        self.manuals_task = None;
        let mut failed = 0;
        for m in &made {
            match m {
                Ok(f) => ide.add_output(app, format!("Made {}", f.display())),
                Err(e) => {
                    failed += 1;
                    ide.add_output(app, format!("Failed: {e}"));
                }
            }
        }
        if failed == 0 {
            let opened = launch_allowed(ide) && ccl::utils::open_document(&dir.to_string_lossy());
            ide.set_status(
                app,
                format!(
                    "{} manuals made in {}{}",
                    made.len(),
                    dir.display(),
                    if opened {
                        ""
                    } else {
                        " (open the folder to read them)"
                    }
                ),
            );
        } else {
            ide.set_status(
                app,
                format!(
                    "{failed} of {} manuals failed (see the Output pane).",
                    made.len()
                ),
            );
        }
    }

    fn built(&mut self, ide: &mut Ide, app: &mut App, result: Result<(), String>) {
        self.building = false;
        self.build_task = None;
        self.dir = None;
        match result {
            Ok(()) => {
                ide.add_output(app, "The help is built.".into());
                if let Some(t) = self.after_build.take() {
                    self.open(ide, app, t);
                }
            }
            Err(e) => {
                ide.add_output(app, format!("Building the help failed:\n{e}"));
                ide.set_status(app, "Building the help failed (see the Output pane).");
            }
        }
    }
}

/// The guide of a dialog, by its caption.
pub fn dialog_topic(caption: &str) -> Topic {
    let c = caption.to_lowercase();
    let page = match () {
        _ if c.starts_with("options") => "ide-tour",
        _ if c.starts_with("new items") => "templates-samples",
        _ if c.contains("build configuration") || c.contains("parameters") => "building-running",
        _ if c.contains("run configuration") || c.contains("run task") => "run-configurations",
        _ if c.starts_with("dependencies")
            || c.starts_with("features of")
            || c.starts_with("version of") =>
        {
            "dependencies"
        }
        _ if c.contains("find in files")
            || c.contains("go to")
            || c.contains("rename")
            || c.contains("quick fix") =>
        {
            "code-editor"
        }
        _ if c.contains("search everywhere") || c.contains("command palette") => "finding-your-way",
        _ if c.contains("package") => "component-packages",
        _ if c.contains("installer") || c.contains("deployment") => "distributing",
        _ if c.contains("menu designer") || c.contains("action") || c.contains("toolbar") => {
            "menus-toolbars-actions"
        }
        _ if c.contains("fields") || c.contains("data") => "data-access",
        _ if c.contains("tab order")
            || c.contains("size")
            || c.contains("scale")
            || c.contains("editing") =>
        {
            "form-designer"
        }
        _ if c.contains("diagram") => "model-views",
        _ if c.contains("tour") => "language-tours",
        _ if c.starts_with("check environment") => "troubleshooting",
        _ if c.starts_with("search help") => "finding-your-way",
        _ if c.contains("set up languages") => "languages",
        _ => {
            return if caption.trim().is_empty() {
                Topic::Contents
            } else {
                Topic::Search(caption.trim().trim_end_matches("...").to_string())
            };
        }
    };
    Topic::Page(page.into())
}

/// F1 in a dialog: its guide in the browser (the IDE is busy, so this
/// finds the help without it).
pub fn open_dialog_help(caption: &str) {
    if std::env::var_os("FINAL_FORGE_NO_BROWSER").is_some() {
        return;
    }
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    let Some(dir) = h::find_help_dir(None, exe.as_deref(), cwd.as_deref()) else {
        return;
    };
    let rel = h::topic_url(&HelpIndex::load(&dir), &dialog_topic(caption));
    let (path, rest) = match rel.find(['#', '?']) {
        Some(i) => (&rel[..i], &rel[i..]),
        None => (rel.as_str(), ""),
    };
    let url = format!("{}{rest}", h::file_url(&dir.join(path)));
    let go = crate::tempdirs::private_temp_dir().join("final-forge-help-open.html");
    if std::fs::write(&go, h::redirect_page(&url)).is_ok() {
        ccl::utils::open_document(&go.to_string_lossy());
    }
}

/// Pages open in a browser unless the IDE runs scripted (no settings
/// file: tests and `--script`) or `FINAL_FORGE_NO_BROWSER` is set.
pub fn launch_allowed(ide: &Ide) -> bool {
    ide.settings_file.is_some() && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none()
}

/// What became of a request to show a help page.
enum Launch {
    Opened,
    /// Not tried: scripted run or `FINAL_FORGE_NO_BROWSER`.
    Skipped,
    /// The browser did not start; the file that was to be shown.
    Failed(String),
}

/// `path` for the shell: no `\\?\` verbatim prefix, which ShellExecute and browsers mishandle.
fn shell_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Shows `page` (the file; `url` is its address with any `#fragment`/`?query`).  A page without
/// those opens directly; otherwise a redirect page carries the browser to the exact place.
/// `FINAL_FORGE_HELP_LAUNCH_LOG` names a file that gets the opened path (and URL) as a line instead
/// of a browser starting (tests).
fn launch_help(ide: &Ide, page: &Path, url: &str, needs_redirect: bool) -> Launch {
    let log = std::env::var_os("FINAL_FORGE_HELP_LAUNCH_LOG");
    if log.is_none() && !launch_allowed(ide) {
        return Launch::Skipped;
    }
    let target = if needs_redirect {
        let go = crate::tempdirs::private_temp_dir().join("final-forge-help-open.html");
        match std::fs::write(&go, h::redirect_page(url)) {
            Ok(()) => go,
            Err(_) => return Launch::Failed(shell_path(page)),
        }
    } else {
        page.to_path_buf()
    };
    let shown = shell_path(&target);
    let opened = match log {
        Some(log) => {
            use std::io::Write;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .and_then(|mut f| writeln!(f, "{shown}\t{url}"))
                .is_ok()
        }
        None => ccl::utils::open_document(&shown),
    };
    if opened {
        Launch::Opened
    } else {
        Launch::Failed(shell_path(page))
    }
}

impl Ide {
    /// The help topic for what has the focus, and a word on it.
    pub fn context_topic(&mut self, app: &mut App, index: &HelpIndex) -> (Topic, String) {
        let focus = app.focused();
        let is = |c: Option<ComponentId>| c.is_some() && c == focus;
        let within = |app: &App, ancestor: Option<ComponentId>| {
            let (Some(a), Some(mut f)) = (ancestor, focus) else {
                return false;
            };
            for _ in 0..64 {
                if f == a {
                    return true;
                }
                match app.control(f).and_then(|c| c.ctl().parent()) {
                    Some(p) => f = p,
                    None => return false,
                }
            }
            false
        };
        let class_of =
            |app: &App, id: ComponentId| app.get_dyn(id).map(|c| c.class_name().to_string());
        // The Object Inspector: the selected property or event.
        for (grid, events) in [(self.inspector, false), (self.events, true)] {
            if is(grid.map(|g| g.id())) {
                let row = grid.and_then(|g| app[g].selected_row().map(|r| r.path.clone()));
                let class = self
                    .inspected(app)
                    .and_then(|c| class_of(app, c))
                    .unwrap_or_default();
                let what = match &row {
                    Some(r) => format!("{class}.{r}"),
                    None => class.clone(),
                };
                let topic = if class.is_empty() {
                    Topic::Page(
                        h::guide_for_area(if events { "events" } else { "inspector" }).into(),
                    )
                } else {
                    Topic::Class { class, member: row }
                };
                return (topic, what);
            }
        }
        // The palette: its selected class.
        if is(self.palette.map(|p| p.id())) || is(self.palette_search.map(|p| p.id())) {
            if let Some(c) = self
                .palette
                .and_then(|p| app[p].selected().map(str::to_string))
            {
                return (
                    Topic::Class {
                        class: c.clone(),
                        member: None,
                    },
                    c,
                );
            }
            return (
                Topic::Page(h::guide_for_area("palette").into()),
                "the Tool Palette".into(),
            );
        }
        // The designer or the Structure tree: the selected component.
        if within(app, self.design_scroll.map(|d| d.id()))
            || is(self.structure.map(|s| s.id()))
            || is(self.selector.map(|s| s.id()))
        {
            if let Some(c) = self.inspected(app).and_then(|c| class_of(app, c)) {
                return (
                    Topic::Class {
                        class: c.clone(),
                        member: None,
                    },
                    c,
                );
            }
            return (
                Topic::Page(h::guide_for_area("designer").into()),
                "the form designer".into(),
            );
        }
        // A code editor: the word at the caret.
        if let Some(e) = self.active_editor(app).filter(|e| is(Some(e.id()))) {
            let word = app[e]
                .word_range_at(app[e].caret())
                .map(|r| app[e].text_in(r))
                .unwrap_or_default();
            if word.is_empty() {
                return (
                    Topic::Page(h::guide_for_area("editor").into()),
                    "the code editor".into(),
                );
            }
            return match index.class(&word) {
                Some(c) => (
                    Topic::Class {
                        class: c.to_string(),
                        member: None,
                    },
                    c.to_string(),
                ),
                None => (Topic::Search(word.clone()), format!("search for {word}")),
            };
        }
        if is(self.explorer.map(|e| e.id())) {
            return (
                Topic::Page(h::guide_for_area("projects").into()),
                "the Projects window".into(),
            );
        }
        if is(self.messages.map(|m| m.id()))
            || is(self.output.map(|m| m.id()))
            || is(self.problems.map(|m| m.id()))
        {
            return (
                Topic::Page(h::guide_for_area("messages").into()),
                "building and running".into(),
            );
        }
        // A tool window of a feature (Database Explorer, SQL, debugger pages, Terminal...): its guide.
        let pages: Vec<(String, ComponentId)> = self
            .features
            .pages
            .iter()
            .map(|p| (p.spec.id.to_string(), p.sheet.id()))
            .collect();
        for (id, sheet) in pages {
            if within(app, Some(sheet))
                && let Some(g) = crate::onboarding::areas::guide_for_page(&id)
            {
                return (Topic::Page(g.into()), format!("the {id} window"));
            }
        }
        // The design page in front: the form.
        if self.active_doc(app).is_none()
            && self.design_group(app).and_then(|p| app[p].active_page())
                == self.design_page.map(|d| d.id())
            && let Some(c) = self.inspected(app).and_then(|c| class_of(app, c))
        {
            return (
                Topic::Class {
                    class: c.clone(),
                    member: None,
                },
                c,
            );
        }
        (Topic::Contents, "contents".into())
    }

    /// Help > Keyboard Shortcuts: a page of every command's current key.
    pub fn open_keyboard_reference(&mut self, app: &mut App) {
        self.open_keyboard_reference_with(app, false);
    }

    /// The cheat sheet; with `print` the browser's print dialog opens too
    /// (Help > Print Keyboard Shortcuts).
    pub fn open_keyboard_reference_with(&mut self, app: &mut App, print: bool) {
        let rows = self.key_rows();
        let (ide_profile, editor_profile) = self.active_key_profiles();
        let note = format!(
            "Your current keys: the {ide_profile} profile for the IDE, {editor_profile} for the editor (Tools > Options > Keyboard changes them; in a code editor its keys win). F1 opens the help of whatever has the focus."
        );
        let page = keyref::html_with("Keyboard Shortcuts", &rows, &note, print);
        let path = crate::tempdirs::private_temp_dir().join("final-forge-keyboard-shortcuts.html");
        if let Err(e) = std::fs::write(&path, page) {
            self.set_status(app, format!("Could not write {}: {e}", path.display()));
            return;
        }
        if launch_allowed(self) && !ccl::utils::open_document(&path.to_string_lossy()) {
            self.set_status(
                app,
                format!("Could not open a browser for {}", path.display()),
            );
            return;
        }
        self.set_status(app, format!("Keyboard shortcuts: {}", path.display()));
    }

    /// Every command with its category and current key.
    pub fn key_rows(&self) -> Vec<KeyRow> {
        let mut seen = std::collections::HashSet::new();
        self.commands
            .iter()
            .filter(|c| seen.insert(keymap::command_key(c.cmd)))
            .map(|c| {
                let (category, command) = keyref::split_name(&c.name);
                let sc = self.shortcut_of(c.cmd);
                KeyRow {
                    category,
                    command,
                    key: if sc.key.is_none() {
                        String::new()
                    } else {
                        sc.to_string()
                    },
                }
            })
            .collect()
    }

    /// The help page F1 or a Help command opened last.
    pub fn last_help_url(&self) -> Option<String> {
        self.feature::<HelpFeature>()
            .and_then(|f| f.last_url.clone())
    }

    /// Opens a help topic by guide name (`getting-started`), for the start
    /// page and the palette.
    pub fn open_help_page(&mut self, app: &mut App, page: &str) {
        let page = page.to_string();
        self.with_feature::<HelpFeature, _>(app, |f, ide, app| f.open(ide, app, Topic::Page(page)));
    }

    /// Opens help topic `topic` (`?` rows of the palette).
    pub fn open_help_topic(&mut self, app: &mut App, topic: Topic) {
        self.with_feature::<HelpFeature, _>(app, |f, ide, app| f.open(ide, app, topic));
    }

    /// The help's topics: `(guide name, page)` and class names.
    pub fn help_topics(&mut self) -> HelpIndex {
        let me: &Ide = self;
        // `dir` needs the feature mutably; look without caching here.
        let configured = me.feature_setting(DIR_SETTING).map(PathBuf::from);
        let exe = std::env::current_exe().ok();
        let cwd = std::env::current_dir().ok();
        h::find_help_dir(configured.as_deref(), exe.as_deref(), cwd.as_deref())
            .map(|d| HelpIndex::load(&d))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogs_open_their_guides() {
        assert_eq!(dialog_topic("Options"), Topic::Page("ide-tour".into()));
        assert_eq!(
            dialog_topic("New Items"),
            Topic::Page("templates-samples".into())
        );
        assert_eq!(
            dialog_topic("Search Everywhere"),
            Topic::Page("finding-your-way".into())
        );
        assert_eq!(
            dialog_topic("Language Tours"),
            Topic::Page("language-tours".into())
        );
        assert_eq!(
            dialog_topic("Check Environment"),
            Topic::Page("troubleshooting".into())
        );
        assert_eq!(
            dialog_topic("Search Help"),
            Topic::Page("finding-your-way".into())
        );
        assert_eq!(
            dialog_topic("Frobnicator..."),
            Topic::Search("Frobnicator".into())
        );
        assert_eq!(dialog_topic(""), Topic::Contents);
    }
}
