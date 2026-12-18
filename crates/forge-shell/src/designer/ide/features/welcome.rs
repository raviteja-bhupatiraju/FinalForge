//! The Start page: a document tab shown when Final Forge starts without a
//! project (and from View > Start Page).  It has the recent projects, New
//! and Open, templates for Rust, Nim and Zig and the polyglot samples, the
//! tip of the day with its key and a button that tries it, links into the
//! help (Getting Started, the tour, What's New, the keyboard reference),
//! each language's toolchain (found, or how to install it) and "Show at
//! startup".

use super::*;
use crate::designer::wizards::Wizard;
use crate::discover::tips::{self, TIPS};
use ccl::stdctrls::{CheckBox, Label, ListBox, ListBoxStyle};

pub const SHOW: &str = "View.StartPage";
const STARTUP_SETTING: &str = "welcome.startup";
/// The first-run hints shown already.
const HINTS_SETTING: &str = "welcome.hints";
/// How the recent projects are listed: `language` (a group per language) or `date`.
const RECENT_MODE_SETTING: &str = "welcome.recent";
/// The language groups of the recent projects that are folded (ids, comma-separated).
const RECENT_FOLDED_SETTING: &str = "welcome.recent_folded";

// The page takes the style's colors (a dark theme gets a dark page).
const LINK: Color = Color::ACCENT;
const DIM: Color = Color::GRAY_TEXT;
const PAGE_BG: Color = Color::WINDOW;
const HEADING: Color = Color::WINDOW_TEXT;
const NOTE_BG: Color = Color::FORM;
/// From this width on the page has two columns.
const WIDE: i32 = 980;

/// What a link of the page does.
#[derive(Clone, Debug)]
enum Act {
    Command(IdeCommand),
    Recent(PathBuf),
    Template(&'static str),
    Help(&'static str),
    TryTip,
    NextTip,
    /// A Getting Started card (`onboarding::checklist`).
    Onboarding(&'static str),
    /// Folds or unfolds a language's recent projects (its id, or `other`).
    ToggleGroup(&'static str),
    /// Lists the recent projects by language (true) or by date.
    RecentMode(bool),
    /// A row of the recent list: opens the project (a group header folds).
    RecentOpen(usize),
    /// Delete on a row: takes the project off the list (Undo brings it back).
    RecentRemove(usize),
    UndoRemove,
    /// Folds or unfolds a section of the page (its id).
    ToggleSection(&'static str),
}

/// What a row of the recent list stands for.
#[derive(Clone, Debug)]
enum RowKind {
    Project(PathBuf),
    Group(&'static str),
}

/// A row of the recent list as drawn.
#[derive(Clone)]
struct RecentRow {
    /// What a screen reader says for the row.
    text: String,
    name: String,
    path: String,
    /// `2 h ago`; for a group header, its count.
    time: String,
    glyph: Option<ccl::graphics::Image>,
    /// The symbol of a character canvas for the same.
    sym: char,
    indent: i32,
    /// A language header (is it folded).
    header: Option<bool>,
}

/// When something was last done, said briefly: `just now`, `5 min ago`, `2 h ago`, `yesterday`,
/// `3 days ago`, `2 wk ago`, `4 mo ago`, `2 y ago` (`now` and `then` are seconds since 1970).
pub fn relative_time(now: u64, then: u64) -> String {
    let d = now.saturating_sub(then);
    match d {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "yesterday".to_string(),
        172_800..=604_799 => format!("{} days ago", d / 86_400),
        604_800..=2_591_999 => format!("{} wk ago", d / 604_800),
        2_592_000..=31_535_999 => format!("{} mo ago", d / 2_592_000),
        _ => format!("{} y ago", d / 31_536_000),
    }
}

/// A language's toolchain as checked: name, found (program and version)
/// or the install hint.
#[derive(Clone, Debug)]
struct ToolStatus {
    name: std::borrow::Cow<'static, str>,
    program: &'static str,
    found: Option<(PathBuf, String)>,
    hint: &'static str,
    server: Option<(&'static str, bool)>,
    /// Nim with no C compiler (it builds nothing without one).
    no_c_compiler: bool,
}

#[derive(Default)]
pub struct WelcomeFeature {
    sheet: Option<Handle<TabSheet>>,
    body: Option<ComponentId>,
    tip: usize,
    toolchains: Option<Vec<ToolStatus>>,
    checking: bool,
    close_hooked: bool,
    /// The page is laid out in two columns (a wide editor area).
    two_cols: bool,
    /// The first idle tick decided whether to show the page.
    started: bool,
    /// What the recent list's rows stand for (by index).
    rows: Vec<RowKind>,
    /// The row that has the selection (`None`: the first project).
    selected_row: Option<usize>,
    /// The project taken off the list last: where it was and when it was opened (for Undo).
    removed: Option<((usize, Option<u64>), PathBuf, ())>,
    /// FEATB-10: the languages of the recent projects, read once on a worker (a folder on
    /// a dead share must not block the page); unknown ones show as "folder".
    recent_langs: std::collections::HashMap<PathBuf, Vec<crate::lang::project_langs::LanguageId>>,
    langs_pending: bool,
}

impl IdeFeature for WelcomeFeature {
    fn id(&self) -> &'static str {
        "welcome"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "S&tart Page")
                .menu("&View")
                .group(FEATURE_GROUP - 1),
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.tip = tips::tip_for_day(tips::today());
        let _ = (ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == SHOW {
            self.show(ide, app);
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.started {
            return;
        }
        self.started = true;
        // A fresh start with no project: the Start page (scripted runs and
        // tests have no settings file and skip it).
        let wanted =
            ide.settings_file.is_some() && ide.feature_setting(STARTUP_SETTING) != Some("off");
        if wanted && ide.project_root.is_none() && ide.docs.is_empty() && !ide.features_form_open()
        {
            self.show(ide, app);
        }
        ide.first_run_hint(app, "start", "Welcome to Final Forge. Help > Product Tour shows you around; F1 opens the help of whatever has the focus; Ctrl+Q searches commands, files, symbols, settings and help.");
    }

    /// File > Close Tab (Ctrl+F4) and Close All close the Start page too.
    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        if self.sheet.is_none_or(|s| s.id() != page) {
            return false;
        }
        self.close(ide, app);
        true
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        // A project that was opened may have changed: its languages are read again.
        if let IdeEvent::ProjectOpened(_) = ev
            && let Some(root) = &ide.project_root
        {
            self.recent_langs.remove(root);
        }
        if let IdeEvent::ProjectOpened(_)
        | IdeEvent::ActiveRootChanged(_)
        | IdeEvent::ProjectClosed(_)
        | IdeEvent::SettingsChanged = ev
            && self.sheet.is_some_and(|s| app.exists(s.id()))
        {
            self.build(ide, app);
        }
        // First-run hints: once each, in the status bar.
        let hint = match ev {
            IdeEvent::FileOpened { .. } => Some((
                "code",
                "Tip: F1 on a word opens its help; the Outline (Shift+Alt+O) lists this file's symbols; Ctrl+Q searches everything.",
            )),
            IdeEvent::ProjectOpened(_) => Some((
                "project",
                "Tip: Ctrl+Q (Search Everywhere) finds any command, file or symbol; Problems (Shift+Ctrl+M) lists the errors by file.",
            )),
            _ => None,
        };
        if let Some((key, text)) = hint {
            ide.first_run_hint(app, key, text);
        }
    }
}

impl WelcomeFeature {
    fn show(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(pc) = ide.editor_pages else { return };
        let me = ide.component_id();
        // The Start tab closes with its close box (the IDE's own handler
        // keeps tabs it does not know).
        if !self.close_hooked {
            self.close_hooked = true;
            app[pc].on_close_tab.add(move |app, sender, a| {
                let page = a.page;
                let ours = app
                    .get::<Ide>(me)
                    .and_then(|ide| ide.feature::<WelcomeFeature>())
                    .and_then(|f| f.sheet)
                    .is_some_and(|s| s.id() == page);
                if ours {
                    // The page control destroys it.
                    a.allow = true;
                    let pc = sender.base().id();
                    app.defer_until_back(pc, move |app| {
                        with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| f.close(ide, app));
                    });
                }
            });
        }
        if self.sheet.is_none_or(|s| !app.exists(s.id())) {
            let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
            app[sheet].set_caption("Start");
            self.sheet = Some(sheet);
            self.build(ide, app);
        }
        if !self.checking && self.toolchains.is_none() {
            self.check_toolchains(ide, app);
        }
        let sheet = self.sheet.map(|s| s.id());
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, sheet));
        ide.editor_page_changed(app);
        ide.set_status(app, "Start page: recent projects, templates, tips and help. View > Start Page opens it again.");
    }

    fn close(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(s) = self.sheet.take().filter(|s| app.exists(s.id())) {
            app.destroy(s.id());
        }
        self.body = None;
        if let Some(pc) = ide.editor_pages {
            let design = ide.design_page.map(|d| d.id());
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, design));
        }
        ide.editor_page_changed(app);
    }

    /// Checks each language's toolchain on a worker thread (running
    /// `--version` can take a moment).
    fn check_toolchains(&mut self, ide: &mut Ide, app: &mut App) {
        self.checking = true;
        let langs: Vec<(
            &'static dyn crate::lang::Language,
            String,
            crate::lang::ToolPaths,
        )> = crate::lang::all()
            .iter()
            .map(|l| {
                (
                    *l,
                    ide.settings.tool_paths(l.id()).toolchain.clone(),
                    ide.settings.tool_paths(l.id()),
                )
            })
            .collect();
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let out: Vec<ToolStatus> = langs
                .into_iter()
                .filter_map(|(l, configured, paths)| {
                    let tc = l.toolchain()?;
                    let found = tc.locate(&configured).map(|p| {
                        let v = tc.version(&p).unwrap_or_default();
                        (p, v)
                    });
                    let found_some = found.is_some();
                    // (rustup's rust-analyzer proxy exists even when the component is not installed.)
                    let server = l.server().map(|s| {
                        (
                            s.name(),
                            s.command(&paths).is_some_and(|(p, _)| {
                                l.id() != "rust"
                                    || !paths.server.trim().is_empty()
                                    || crate::designer::toolchain::analyzer_problem(&p).is_none()
                            }),
                        )
                    });
                    Some(ToolStatus {
                        name: l.name().into(),
                        program: tc.program(),
                        found,
                        hint: tc.install_hint(),
                        server,
                        no_c_compiler: l.id() == "nim"
                            && found_some
                            && !crate::lang::nim_cc::available(),
                    })
                })
                .collect();
            // The toolchains inside each WSL distribution (Run > Select Target).
            let mut out = out;
            for d in crate::remote::wsl::distros() {
                // Helper distributions are not toolchain targets; a stopped one is not started
                // just to show this page.
                if d.starts_with("docker-desktop") || d.starts_with("rancher-desktop") {
                    continue;
                }
                let Some(tools) = crate::remote::wsl::tools_known(&d) else {
                    out.push(ToolStatus {
                        name: format!("WSL {d}").into(),
                        program: "",
                        found: None,
                        hint: "not checked yet (Tools > WSL Toolchains checks it)",
                        server: None,
                        no_c_compiler: false,
                    });
                    continue;
                };
                let have: Vec<String> = tools
                    .iter()
                    .filter(|t| ["cargo", "nim", "zig", "gdb", "perf"].contains(&t.name.as_str()))
                    .map(|t| {
                        format!(
                            "{} {}",
                            t.name,
                            t.version
                                .split_whitespace()
                                .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
                                .unwrap_or("")
                        )
                    })
                    .collect();
                let name = format!("WSL {d}").into();
                let found = (!have.is_empty())
                    .then(|| (PathBuf::from(format!("wsl -d {d}")), have.join(", ")));
                out.push(ToolStatus { name, program: "", found, hint: "No Rust, Nim or Zig toolchain found in it (Tools > WSL Toolchains says how to install them).", server: None, no_c_compiler: false });
            }
            sender.queue(move |app| {
                with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                    f.checking = false;
                    f.toolchains = Some(out);
                    if f.sheet.is_some_and(|s| app.exists(s.id())) {
                        f.build(ide, app);
                    }
                });
            });
        });
    }

    /// (Re)makes the page's content.
    fn build(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sheet) = self.sheet else { return };
        if let Some(b) = self.body.take() {
            app.destroy(b);
        }
        let me = ide.component_id();
        let app_sender = app.sender();
        let sb = app.create_control::<ScrollBox>(Some(me), sheet.id());
        {
            let s = &mut app[sb];
            s.ctl.set_align(Align::Client);
            s.ctl.set_border_style(BorderStyle::None);
            s.ctl.set_color(PAGE_BG);
            s.increment = 24;
            // A narrower or wider area: one column or two.
            s.ctl.on_resize.add(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                        let wide = ide.editor_pages.is_some_and(|p| app[p].ctl.width() >= WIDE);
                        if f.two_cols != wide && f.body == Some(sid) {
                            f.build(ide, app);
                        }
                    });
                });
            });
        }
        self.body = Some(sb.id());
        let parent = sb.id();
        self.two_cols = ide.editor_pages.is_some_and(|p| app[p].ctl.width() >= WIDE);
        let mut ui = Ui {
            app: &mut *app,
            me,
            parent,
        };

        // Compact (the default) keeps the page dense: tighter headings, buttons and rows.
        let compact = ccl::styles::tokens::density() == ccl::styles::tokens::Density::Compact;
        let (step, sub, head, btn_h, btn_step, gap) = if compact {
            (36, 17, 26, 22, 24, 10)
        } else {
            (42, 19, 30, 24, 27, 16)
        };
        let folded: Vec<String> = ide
            .feature_setting(RECENT_FOLDED_SETTING)
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let open = |section: &str| !folded.iter().any(|f| *f == format!("sec:{section}"));
        let dim_font = Font {
            size: 8,
            ..Font::default()
        };

        // ---- the banner: the mark, the name, what it is ----
        ui.mark("cog|#B7410E", 28, if compact { 14 } else { 18 }, 28);
        ui.text(
            "Final Forge",
            Rect::bounds(64, if compact { 10 } else { 14 }, 600, 32),
            Font {
                size: 20,
                ..Font::default().with_style(FontStyle::Bold)
            },
            Color::Rgb(183, 65, 14),
        );
        ui.text(
            "Design, write, build and debug native programs in Rust, Nim and Zig.",
            Rect::bounds(66, if compact { 44 } else { 50 }, 820, 20),
            Font {
                size: 11,
                ..Font::default()
            },
            DIM,
        );

        // ---- left: start, recent, templates ----
        let x = 30;
        let mut y = if compact { 80 } else { 96 };
        ui.heading("Get started", x, y);
        y += head;
        let key = |cmd: IdeCommand| {
            let sc = ide.shortcut_of(cmd);
            if sc.key.is_none() {
                String::new()
            } else {
                format!("   {sc}")
            }
        };
        // Real buttons: they take the keyboard focus (Tab, Enter) and read as actions without hover.
        for (i, (caption, cmd)) in [
            ("New project from a template...", IdeCommand::NewItems),
            ("Open a project...", IdeCommand::OpenProject),
            ("Open a folder...", IdeCommand::OpenFolder),
            ("Open a file...", IdeCommand::Open),
            (
                "Connect to a database...",
                IdeCommand::Ext(ExtCommand("DbExplorer.NewConnection")),
            ),
            (
                "Use the demo database (Harbor Foods)",
                IdeCommand::Ext(ExtCommand("DemoDb.AddHarborFoods")),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            ui.action(
                &format!("{caption}{}", key(cmd)),
                Rect::bounds(x, y, 320, btn_h),
                Act::Command(cmd),
                i == 0,
            );
            y += btn_step;
        }
        y += gap;
        let recent_open = open("recent");
        ui.heading_toggle("Recent projects", x, y, "recent", recent_open);
        y += head;
        let recent: Vec<PathBuf> = ide.recent_projects().iter().take(10).cloned().collect();
        // Never touches a recent folder here: the languages come from the cache.
        let langs_of: Vec<Vec<crate::lang::project_langs::LanguageId>> = recent
            .iter()
            .map(|p| self.recent_langs.get(p).cloned().unwrap_or_default())
            .collect();
        if !self.langs_pending && recent.iter().any(|p| !self.recent_langs.contains_key(p)) {
            self.langs_pending = true;
            let me = ide.component_id();
            let paths: Vec<PathBuf> = recent
                .iter()
                .filter(|p| !self.recent_langs.contains_key(*p))
                .cloned()
                .collect();
            ccl::par::spawn_ui_with(
                app_sender,
                "welcome-recent",
                move || {
                    paths
                        .into_iter()
                        .map(|p| {
                            let l = crate::lang::project_langs::recent_languages(&p);
                            (p, l)
                        })
                        .collect::<Vec<_>>()
                },
                move |app, found| {
                    with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                        f.recent_langs.extend(found);
                        f.langs_pending = false;
                        if f.sheet.is_some_and(|s| app.exists(s.id())) {
                            f.build(ide, app);
                        }
                    });
                },
            );
        }
        let language_of = |p: &Path| {
            recent
                .iter()
                .position(|r| r == p)
                .map(|i| langs_of[i].clone())
                .unwrap_or_default()
        };
        let groups = crate::lang::project_langs::group_recent(&recent, &language_of);
        // Grouping a list of one language adds a header and nothing else: no toggle, no header.
        let groupable = groups.len() > 1;
        // (By date unless asked: seven projects in six groups push the rest of the page away.)
        let by_language = groupable && ide.feature_setting(RECENT_MODE_SETTING) == Some("language");
        self.rows.clear();
        if recent_open {
            if groupable {
                let (caption, to) = if by_language {
                    ("by language  (list by date)", false)
                } else {
                    ("by date  (group by language)", true)
                };
                ui.link(caption, x + 200, y - head + 2, 240, Act::RecentMode(to));
            }
            // The last removal, with its Undo (the Delete key; nothing is lost).
            if let Some((_, p, _)) = &self.removed {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string());
                ui.text(
                    &format!("Removed {name} from the list."),
                    Rect::bounds(x + 2, y, 300, 18),
                    dim_font.clone(),
                    DIM,
                );
                ui.link("Undo", x + 300, y - 2, 60, Act::UndoRemove);
                y += 20;
            }
            if recent.is_empty() {
                ui.text(
                    "No recent projects yet: make one from a template below, or open one.",
                    Rect::bounds(x, y, 440, 20),
                    Font::default(),
                    DIM,
                );
                y += 26;
            } else {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let view = |p: &PathBuf, indent: i32| {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.display().to_string());
                    let langs = language_of(p);
                    let lang = if langs.is_empty() {
                        "folder".to_string()
                    } else {
                        langs
                            .iter()
                            .map(|l| crate::lang::project_langs::display_name(l))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    };
                    let glyph = langs
                        .first()
                        .map_or("folder", |l| crate::lang::project_langs::glyph(l));
                    ccl::icons::register_all();
                    let time = ide
                        .recent_opened_at(p)
                        .map(|t| relative_time(now, t))
                        .unwrap_or_default();
                    RecentRow {
                        text: format!(
                            "{name}, {lang}, {}{}",
                            p.display(),
                            if time.is_empty() {
                                String::new()
                            } else {
                                format!(", {time}")
                            }
                        ),
                        name,
                        path: p.display().to_string(),
                        time,
                        glyph: ccl::icons::spec_image(glyph, 16),
                        sym: langs
                            .first()
                            .map_or(ccl::filekind::FileKind::Folder.glyph(), |l| {
                                crate::lang::project_langs::cell_glyph(l)
                            }),
                        indent,
                        header: None,
                    }
                };
                let mut rows: Vec<RecentRow> = Vec::new();
                if by_language {
                    for g in &groups {
                        let id: &'static str = g.language.unwrap_or("other");
                        let is_folded = folded.iter().any(|f| f == id);
                        ccl::icons::register_all();
                        let name = g.language.map_or(
                            "Other".to_string(),
                            crate::lang::project_langs::display_name,
                        );
                        self.rows.push(RowKind::Group(id));
                        rows.push(RecentRow {
                            text: format!(
                                "{name}, {} project{}, {}",
                                g.items.len(),
                                if g.items.len() == 1 { "" } else { "s" },
                                if is_folded { "folded" } else { "open" }
                            ),
                            name,
                            path: String::new(),
                            time: format!("{}", g.items.len()),
                            glyph: ccl::icons::spec_image(
                                g.language
                                    .map_or("folder", crate::lang::project_langs::glyph),
                                16,
                            ),
                            sym: g.language.map_or(
                                ccl::filekind::FileKind::Folder.glyph(),
                                crate::lang::project_langs::cell_glyph,
                            ),
                            indent: 0,
                            header: Some(is_folded),
                        });
                        if !is_folded {
                            for p in &g.items {
                                self.rows.push(RowKind::Project(p.clone()));
                                rows.push(view(p, 22));
                            }
                        }
                    }
                } else {
                    for p in &recent {
                        self.rows.push(RowKind::Project(p.clone()));
                        rows.push(view(p, 0));
                    }
                }
                let first = self
                    .rows
                    .iter()
                    .position(|r| matches!(r, RowKind::Project(_)))
                    .unwrap_or(0);
                let selected =
                    self.selected_row
                        .map_or(first, |r| r.min(self.rows.len() - 1)) as i32;
                let rh = if compact { 22 } else { 26 };
                y += ui.recent_list(rows, selected, x, y, 440, rh) + 6;
            }
        }
        y += gap;
        let templates_open = open("templates");
        ui.heading_toggle("New from a template", x, y, "templates", templates_open);
        y += head;
        if templates_open {
            for (caption, key, about) in [
                // The common types every language's New Items category starts with (Rust here; New Items has the rest).
                (
                    "Application",
                    "application",
                    "an empty main form: drop components, write handlers, F9 runs it",
                ),
                (
                    "Button and Event Demo",
                    "button_demo",
                    "a form with a button whose click handler is written: run it, see events work",
                ),
                (
                    "Console Application",
                    "console",
                    "hello world, arguments and an exit code, ready to build and debug",
                ),
                (
                    "Library",
                    "library",
                    "a reusable crate with one function and a test",
                ),
                (
                    "Sample: Polyglot (Rust + Zig + Nim)",
                    "polyglot_sample",
                    "one program, three languages, through the C ABI",
                ),
                (
                    "Sample: Component Gallery",
                    "gallery_sample",
                    "every CCL component on one form",
                ),
            ] {
                ui.link(caption, x, y, 420, Act::Template(key));
                ui.text(
                    about,
                    Rect::bounds(x + 2, y + sub, 440, 18),
                    dim_font.clone(),
                    DIM,
                );
                y += step;
            }
            ui.link(&format!("The same starting points in Go, Nim, Zig, Python, C++, Web... and more (New Items){}", key(IdeCommand::NewItems)), x, y, 420, Act::Command(IdeCommand::NewItems));
            y += 20;
        }
        let left_bottom = y + 10;

        // ---- right: checklist, tip, learn, toolchains ----
        let (x, mut y) = if self.two_cols {
            (520, if compact { 80 } else { 96 })
        } else {
            (30, left_bottom + 10)
        };
        let progress = ide.onboarding_progress();
        let started_open = open("started");
        ui.heading_toggle(
            &format!("Getting started  ({})", progress.text()),
            x,
            y,
            "started",
            started_open,
        );
        y += head;
        if started_open {
            for item in crate::onboarding::checklist::ITEMS {
                let done = progress.is_done(item.key);
                ui.text(
                    if done { "\u{2714}" } else { "\u{25CB}" },
                    Rect::bounds(x, y, 18, 20),
                    Font::default().with_style(FontStyle::Bold),
                    if done { Color::Rgb(26, 127, 55) } else { DIM },
                );
                ui.link(item.title, x + 20, y, 400, Act::Onboarding(item.key));
                ui.text(
                    item.about,
                    Rect::bounds(x + 22, y + sub, 420, 18),
                    dim_font.clone(),
                    DIM,
                );
                y += step;
            }
        }
        y += gap;
        ui.heading("Did you know?", x, y);
        y += head;
        let tip = TIPS[self.tip % TIPS.len()];
        let (tip_key, menu_path) = ide.tip_key(tip.command);
        let text = tips::tip_text(&tip, &tip_key, &menu_path);
        let box_ = ui.app.create_control::<Panel>(Some(me), parent);
        {
            let p = &mut ui.app[box_];
            p.ctl.set_bounds(x, y, 420, if compact { 96 } else { 104 });
            p.ctl.set_color(NOTE_BG);
            p.bevel_outer = BevelKind::None;
            p.border_width = 1;
        }
        let saved = ui.parent;
        ui.parent = box_.id();
        let t = ui.text(
            &text,
            Rect::bounds(12, 8, 396, 56),
            Font::default(),
            HEADING,
        );
        ui.app[t].set_word_wrap(true);
        let try_caption = if tip_key.is_empty() {
            "Try it".to_string()
        } else {
            format!("Try it ({tip_key})")
        };
        let by = if compact { 68 } else { 76 };
        ui.link(&try_caption, 12, by, 180, Act::TryTip);
        ui.link("Next tip", 300, by, 100, Act::NextTip);
        ui.parent = saved;
        y += if compact { 106 } else { 124 };
        let learn_open = open("learn");
        ui.heading_toggle("Learn", x, y, "learn", learn_open);
        y += head;
        let palette_key = ide.tip_key(super::palette::EVERYWHERE).0;
        if learn_open {
            for (caption, act, about) in [
                (
                    "Getting started",
                    Act::Help("getting-started"),
                    "your first form, its code, and running it",
                ),
                (
                    "A tour of the IDE",
                    Act::Help("ide-tour"),
                    "the windows, the menus and where things are",
                ),
                (
                    "Learn Rust, Nim or Zig: language tours",
                    Act::Command(IdeCommand::Ext(ExtCommand(super::tour::OPEN))),
                    "tutorial projects: a lesson per feature, F9 runs it, Ctrl+Alt+K checks the exercises",
                ),
                (
                    "What's new",
                    Act::Help("whats-new"),
                    "the Start page, F1 help, Search Everywhere, Outline...",
                ),
                (
                    "Keyboard shortcuts",
                    Act::Command(IdeCommand::Ext(ExtCommand(super::help::KEYS))),
                    "every key as you have them mapped",
                ),
                (
                    "Component Gallery sample",
                    Act::Template("gallery_sample"),
                    "every CCL component on one form, to run and take apart",
                ),
                (
                    "Search Everywhere",
                    Act::Command(IdeCommand::Ext(ExtCommand(super::palette::EVERYWHERE))),
                    "commands, files, symbols, settings, help in one box",
                ),
                (
                    "Component reference",
                    Act::Help("components"),
                    "every CCL component, property and event (F1 on one)",
                ),
                (
                    "Polyglot programming",
                    Act::Help("polyglot"),
                    "Rust with Zig, Nim, C and Python",
                ),
            ] {
                let caption = if caption == "Search Everywhere" && !palette_key.is_empty() {
                    format!("{caption} ({palette_key})")
                } else {
                    caption.to_string()
                };
                ui.link(&caption, x, y, 420, act);
                ui.text(
                    about,
                    Rect::bounds(x + 2, y + sub, 440, 18),
                    dim_font.clone(),
                    DIM,
                );
                y += step;
            }
        }
        y += gap;
        let tools_open = open("tools");
        ui.heading_toggle("Languages and toolchains", x, y, "tools", tools_open);
        y += head;
        if tools_open {
            match &self.toolchains {
                None => {
                    ui.text(
                        "Checking the toolchains...",
                        Rect::bounds(x, y, 420, 20),
                        Font::default(),
                        DIM,
                    );
                    y += 26;
                }
                Some(list) => {
                    for s in list {
                        let (mark, color, line) = match &s.found {
                            Some((p, v)) => (
                                "\u{2714}",
                                Color::Rgb(26, 127, 55),
                                format!(
                                    "{}: {}",
                                    s.name,
                                    if v.is_empty() {
                                        p.display().to_string()
                                    } else {
                                        v.clone()
                                    }
                                ),
                            ),
                            None if s.program.is_empty() => (
                                "\u{2716}",
                                Color::Rgb(207, 34, 46),
                                format!("{}: no toolchain", s.name),
                            ),
                            None => (
                                "\u{2716}",
                                Color::Rgb(207, 34, 46),
                                format!("{}: {} not found", s.name, s.program),
                            ),
                        };
                        ui.text(
                            mark,
                            Rect::bounds(x, y, 18, 20),
                            Font::default().with_style(FontStyle::Bold),
                            color,
                        );
                        ui.text(
                            &line,
                            Rect::bounds(x + 20, y, 400, 20),
                            Font::default(),
                            HEADING,
                        );
                        let detail = detail_of(
                            s.found.is_some(),
                            s.program.is_empty(),
                            s.server,
                            s.hint,
                            s.no_c_compiler,
                        );
                        let d = ui.text(
                            &detail,
                            Rect::bounds(x + 20, y + sub, 400, 32),
                            dim_font.clone(),
                            DIM,
                        );
                        ui.app[d].set_word_wrap(true);
                        y += if compact { 44 } else { 50 };
                    }
                }
            }
        }
        let bottom = left_bottom.max(y) + 10;
        let show = ui.app.create_control::<CheckBox>(Some(me), parent);
        {
            let c = &mut ui.app[show];
            c.set_caption("Show the Start page when Final Forge starts without a project");
            c.set_checked(ide.feature_setting(STARTUP_SETTING) != Some("off"));
            c.ctl.set_bounds(30, bottom, 460, 20);
            c.ctl.set_color(PAGE_BG);
            c.ctl.on_click.set(move |app, sender, _| {
                let on = sender
                    .downcast_ref::<CheckBox>()
                    .is_some_and(|c| c.checked());
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.settings
                            .features
                            .set(STARTUP_SETTING, if on { "" } else { "off" });
                        if ide.settings_file.is_some() {
                            ide.save_settings(app);
                        }
                    });
                });
            });
        }
        let (nx, ny) = if self.two_cols {
            (520, bottom + 2)
        } else {
            (30, bottom + 26)
        };
        ui.text("View > Start Page opens this page again.  F1 opens the help of whatever has the focus.", Rect::bounds(nx, ny, 440, 20), Font { size: 8, ..Font::default() }, DIM);
        app.with_taken_as::<ScrollBox, _>(sb, |app, s| s.update_range(app));
    }

    fn act(&mut self, ide: &mut Ide, app: &mut App, act: Act) {
        // (An Undo offer lasts until the next thing done on the page.)
        if !matches!(act, Act::RecentRemove(_) | Act::UndoRemove) {
            self.removed = None;
        }
        match act {
            Act::RecentOpen(i) => {
                self.selected_row = Some(i);
                match self.rows.get(i).cloned() {
                    Some(RowKind::Project(p)) => self.act(ide, app, Act::Recent(p)),
                    Some(RowKind::Group(id)) => self.act(ide, app, Act::ToggleGroup(id)),
                    None => {}
                }
            }
            Act::RecentRemove(i) => {
                if let Some(RowKind::Project(p)) = self.rows.get(i).cloned() {
                    if let Some(at) = ide.forget_recent(app, &p) {
                        self.removed = Some((at, p.clone(), ()));
                        ide.set_status(
                            app,
                            format!(
                                "Removed {} from the recent projects. Undo is on the Start page.",
                                p.display()
                            ),
                        );
                    }
                    self.selected_row = Some(i);
                    self.build(ide, app);
                }
            }
            Act::UndoRemove => {
                if let Some((at, p, ())) = self.removed.take() {
                    ide.restore_recent(app, &p, at);
                    self.build(ide, app);
                }
            }
            Act::ToggleSection(id) => {
                let key = format!("sec:{id}");
                let mut folded: Vec<String> = ide
                    .feature_setting(RECENT_FOLDED_SETTING)
                    .unwrap_or_default()
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if let Some(i) = folded.iter().position(|f| *f == key) {
                    folded.remove(i);
                } else {
                    folded.push(key);
                }
                ide.set_feature_setting(app, RECENT_FOLDED_SETTING, folded.join(","));
                self.build(ide, app);
            }
            Act::Command(cmd) => ide.execute(app, cmd),
            Act::Recent(p) => {
                if !p.is_dir() {
                    ide.set_status(app, format!("{} is not there any more.", p.display()));
                    return;
                }
                ide.open_project_dir(app, &p);
            }
            Act::Template(key) => ide.start_from_template(app, key),
            Act::Help(page) => ide.open_help_page(app, page),
            Act::TryTip => {
                let tip = TIPS[self.tip % TIPS.len()];
                match ide.command_by_key(tip.command) {
                    Some(cmd) => ide.execute(app, cmd),
                    None => ide.set_status(app, "That command is not available in this build."),
                }
            }
            Act::Onboarding(key) => {
                ide.onboarding_do(app, key);
                // (A tick made while this runs cannot rebuild the page itself.)
                if self.sheet.is_some_and(|s| app.exists(s.id())) {
                    self.build(ide, app);
                }
            }
            Act::NextTip => {
                self.tip = (self.tip + 1) % TIPS.len();
                self.build(ide, app);
            }
            Act::ToggleGroup(id) => {
                let mut folded: Vec<String> = ide
                    .feature_setting(RECENT_FOLDED_SETTING)
                    .unwrap_or_default()
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if let Some(i) = folded.iter().position(|f| f == id) {
                    folded.remove(i);
                } else {
                    folded.push(id.to_string());
                }
                ide.set_feature_setting(app, RECENT_FOLDED_SETTING, folded.join(","));
                self.build(ide, app);
            }
            Act::RecentMode(by_language) => {
                ide.set_feature_setting(
                    app,
                    RECENT_MODE_SETTING,
                    if by_language { "language" } else { "date" },
                );
                // File > Reopen groups the same way.
                ide.rebuild_reopen_menu(app);
                self.build(ide, app);
            }
        }
    }
}

/// Makes the page's controls.
struct Ui<'a> {
    app: &'a mut App,
    me: ComponentId,
    parent: ComponentId,
}

impl Ui<'_> {
    fn text(&mut self, text: &str, r: Rect, font: Font, color: Color) -> Handle<Label> {
        let l = self.app.create_control::<Label>(Some(self.me), self.parent);
        let lab = &mut self.app[l];
        lab.ctl.set_auto_size(false);
        lab.set_caption(text.to_string());
        lab.ctl.set_bounds_rect(r);
        lab.ctl.set_font(Font { color, ..font });
        l
    }

    /// The app mark (an icon, `size` pixels) at `x`, `y`.
    fn mark(&mut self, spec: &str, x: i32, y: i32, size: i32) {
        ccl::icons::register_all();
        let Some(img) = ccl::icons::spec_image(spec, size) else {
            return;
        };
        let c = self
            .app
            .create_control::<ccl::extctrls::ImageControl>(Some(self.me), self.parent);
        let c = &mut self.app[c];
        c.ctl.set_bounds(x, y, size, size);
        c.set_picture(Some(img));
    }

    /// A section heading that folds and unfolds the section (a click, or the keyboard on the arrow).
    fn heading_toggle(&mut self, text: &str, x: i32, y: i32, id: &'static str, open: bool) {
        let me = self.me;
        let l = self.text(
            &format!("{} {text}", if open { "\u{25BE}" } else { "\u{25B8}" }),
            Rect::bounds(x, y, 420, 24),
            Font {
                size: 13,
                ..Font::default().with_style(FontStyle::Bold)
            },
            HEADING,
        );
        let lab = &mut self.app[l];
        lab.ctl.set_cursor(Cursor::HandPoint);
        lab.ctl.set_hint(if open {
            "Click to fold this section"
        } else {
            "Click to unfold this section"
        });
        lab.ctl.set_show_hint(true);
        lab.ctl.on_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                    f.act(ide, app, Act::ToggleSection(id))
                });
            });
        });
    }

    /// The recent projects as one owner-drawn list: Up and Down move, Enter opens, Delete takes the
    /// project off the list, the mouse highlights the row under it.  Returns its height.
    fn recent_list(
        &mut self,
        rows: Vec<RecentRow>,
        selected: i32,
        x: i32,
        y: i32,
        w: i32,
        rh: i32,
    ) -> i32 {
        use std::cell::Cell;
        use std::rc::Rc;
        let me = self.me;
        let lb = self.app.create_control::<ListBox>(Some(me), self.parent);
        let h = rows.len() as i32 * rh;
        let rows = Rc::new(rows);
        let hot = Rc::new(Cell::new(-1i32));
        {
            let l = &mut self.app[lb];
            l.ctl.set_bounds(x, y, w, h);
            l.ctl.set_border_style(BorderStyle::None);
            l.ctl.set_color(PAGE_BG);
            l.set_style(ListBoxStyle::OwnerDrawFixed);
            l.set_item_height(rh);
            l.ctl.set_cursor(Cursor::HandPoint);
            l.ctl
                .set_hint("Up and Down choose, Enter opens, Delete takes it off the list");
            l.ctl.set_show_hint(true);
            for r in rows.iter() {
                l.items_mut().add(r.text.clone());
            }
            l.set_item_index(selected);
        }
        let (draw_rows, draw_hot) = (rows.clone(), hot.clone());
        self.app[lb].on_draw_item.set(move |_app, sender, c, a| {
            let Some(l) = sender.downcast_ref::<ListBox>() else {
                return;
            };
            let Some(row) = draw_rows.get(a.index as usize) else {
                return;
            };
            let tk = ccl::styles::tokens::current();
            let r = a.rect;
            let focused = l.ctl.focused();
            if a.state.selected && focused {
                c.fill_rect(r, tk.accent_subtle);
            } else if a.state.hot || draw_hot.get() == a.index {
                c.fill_rect(r, tk.hover);
            } else if a.state.selected {
                c.fill_rect(r, ccl::visuals::mix(PAGE_BG, tk.hover, 0.5));
            }
            if a.state.selected && focused {
                c.fill_rect(Rect::new(r.left, r.top, r.left + 2, r.bottom), tk.accent);
            }
            let base = l.ctl.font.clone();
            let (name_font, dim_font) = (
                Font {
                    size: 10,
                    color: if row.header.is_some() {
                        tk.text
                    } else {
                        tk.accent_text
                    },
                    ..base.clone()
                },
                Font {
                    size: 8,
                    color: tk.text_muted,
                    ..base.clone()
                },
            );
            let name_font = if row.header.is_some() {
                name_font.with_style(FontStyle::Bold)
            } else {
                name_font
            };
            let mut tx = r.left + 6 + row.indent;
            if let Some(folded) = row.header {
                c.text_rect(
                    Rect::new(tx, r.top, tx + 12, r.bottom),
                    if folded { "\u{25B8}" } else { "\u{25BE}" },
                    &name_font,
                    tk.text,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                tx += 14;
            }
            if c.character_cell().is_some() {
                c.text_rect(
                    Rect::new(tx, r.top, tx + 12, r.bottom),
                    &row.sym.to_string(),
                    &name_font,
                    name_font.color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            } else if let Some(img) = &row.glyph {
                c.draw_image(Point::new(tx, r.top + (r.height() - img.height) / 2), img);
            }
            tx += 22;
            let right = r.right - 8;
            let time_w = if row.time.is_empty() {
                0
            } else {
                c.text_width(&row.time, &dim_font) + 10
            };
            let name_w = c.text_width(&row.name, &name_font);
            let name_room = (right - time_w - tx).max(0);
            c.text_rect(
                Rect::new(tx, r.top, tx + name_room, r.bottom),
                &row.name,
                &name_font,
                name_font.color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if row.header.is_some() {
                // A group's count, dim, after its name.
                c.text_rect(
                    Rect::new(tx + name_w + 8, r.top, right, r.bottom),
                    &format!("({})", row.time),
                    &dim_font,
                    dim_font.color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            } else {
                if !row.time.is_empty() {
                    c.text_rect(
                        Rect::new(right - time_w, r.top, right, r.bottom),
                        &row.time,
                        &dim_font,
                        dim_font.color,
                        Alignment::RightJustify,
                        TextLayout::Center,
                    );
                }
                // The path takes what is left, cut from the left so the end (the project's folder) shows.
                let px = tx + name_w + 12;
                let room = right - time_w - px;
                if room > 30 {
                    let mut path = row.path.clone();
                    if c.text_width(&path, &dim_font) > room {
                        let chars: Vec<char> = row.path.chars().collect();
                        let mut cut = 1;
                        while cut < chars.len()
                            && c.text_width(
                                &format!("\u{2026}{}", chars[cut..].iter().collect::<String>()),
                                &dim_font,
                            ) > room
                        {
                            cut += 1;
                        }
                        path = format!(
                            "\u{2026}{}",
                            chars[cut.min(chars.len())..].iter().collect::<String>()
                        );
                    }
                    c.text_rect(
                        Rect::new(px, r.top, px + room, r.bottom),
                        &path,
                        &dim_font,
                        dim_font.color,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
            }
            a.handled = true;
        });
        let move_hot = hot.clone();
        self.app[lb].ctl.on_mouse_move.set(move |app, sender, a| {
            let sid = sender.base().id();
            let i = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_at_pos(app, Point::new(a.x, a.y), true));
            if move_hot.get() != i {
                move_hot.set(i);
                if let Some(l) = app.get_mut::<ListBox>(sid) {
                    l.ctl.invalidate();
                }
            }
        });
        let leave_hot = hot;
        self.app[lb].ctl.on_mouse_leave.set(move |app, sender, _| {
            if leave_hot.replace(-1) != -1
                && let Some(l) = app.get_mut::<ListBox>(sender.base().id())
            {
                l.ctl.invalidate();
            }
        });
        self.app[lb].ctl.on_mouse_up.set(move |app, sender, a| {
            if a.button != MouseButton::Left {
                return;
            }
            let i = sender
                .downcast_ref::<ListBox>()
                .map_or(-1, |l| l.item_at_pos(app, Point::new(a.x, a.y), true));
            if i >= 0 {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                        f.act(ide, app, Act::RecentOpen(i as usize))
                    });
                });
            }
        });
        self.app[lb].ctl.on_key_down.set(move |app, sender, a| {
            let act = match a.key {
                Some(VirtualKey::RETURN) | Some(VirtualKey::SPACE) => {
                    Act::RecentOpen as fn(usize) -> Act
                }
                Some(VirtualKey::DELETE) => Act::RecentRemove as fn(usize) -> Act,
                _ => return,
            };
            let sid = sender.base().id();
            let Some(i) = sender
                .downcast_ref::<ListBox>()
                .map(|l| l.item_index())
                .filter(|i| *i >= 0)
            else {
                return;
            };
            a.key = None;
            app.defer_until_back(sid, move |app| {
                with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| {
                    f.act(ide, app, act(i as usize))
                });
            });
        });
        h
    }

    fn heading(&mut self, text: &str, x: i32, y: i32) {
        self.text(
            text,
            Rect::bounds(x, y, 420, 24),
            Font {
                size: 13,
                ..Font::default().with_style(FontStyle::Bold)
            },
            HEADING,
        );
    }

    /// A push button that runs `act` (the first, `primary` one is the default button).
    fn action(&mut self, text: &str, r: Rect, act: Act, primary: bool) {
        let b = self
            .app
            .create_control::<ccl::stdctrls::Button>(Some(self.me), self.parent);
        let me = self.me;
        let btn = &mut self.app[b];
        btn.set_caption(text.to_string());
        btn.ctl.set_bounds_rect(r);
        btn.ctl.set_tab_stop(true);
        btn.set_default(primary);
        btn.ctl.on_click.set(move |app, sender, _| {
            let act = act.clone();
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| f.act(ide, app, act));
            });
        });
    }

    fn link(&mut self, text: &str, x: i32, y: i32, w: i32, act: Act) -> Handle<Label> {
        let l = self.text(
            text,
            Rect::bounds(x, y, w, 20),
            Font {
                size: 10,
                ..Font::default()
            },
            LINK,
        );
        let me = self.me;
        let lab = &mut self.app[l];
        lab.set_hot_track(true);
        lab.set_hot_track_color(Color::Rgb(183, 65, 14));
        lab.ctl.set_cursor(Cursor::HandPoint);
        lab.ctl.on_click.set(move |app, sender, _| {
            let act = act.clone();
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<WelcomeFeature, _>(app, me, |f, ide, app| f.act(ide, app, act));
            });
        });
        l
    }
}

impl Ide {
    /// The current key of the command with settings key `key`, and its
    /// menu path (`View > Command Palette`) for when it has none.
    pub fn tip_key(&self, key: &str) -> (String, String) {
        let Some(c) = self
            .commands
            .iter()
            .find(|c| keymap::command_key(c.cmd) == key)
        else {
            return (String::new(), String::new());
        };
        let sc = self.shortcut_of(c.cmd);
        let k = if sc.key.is_none() {
            String::new()
        } else {
            sc.to_string()
        };
        (k, c.name.replace(": ", " > "))
    }

    /// The command with settings key `key` (`QuickOpen`, `Help.Context`).
    pub fn command_by_key(&self, key: &str) -> Option<IdeCommand> {
        self.commands
            .iter()
            .find(|c| keymap::command_key(c.cmd) == key)
            .map(|c| c.cmd)
    }

    /// A Start page template: made in the scratch folder and opened, as
    /// New Items does (File > Save puts it where the user wants).
    pub fn start_from_template(&mut self, app: &mut App, key: &str) {
        let Some(kind) = Wizard::all().into_iter().find(|w| w.key() == Some(key)) else {
            self.set_status(
                app,
                format!(
                    "The {key} template is not in this build; New Items lists the ones there are."
                ),
            );
            self.execute(app, IdeCommand::NewItems);
            return;
        };
        if !self.confirm_discard(app) || !self.confirm_close_docs(app) {
            return;
        }
        self.close_project_now(app);
        let dir = match Self::clear_scratch() {
            Ok(d) => d,
            Err(e) => {
                self.set_status(
                    app,
                    format!(
                        "Could not empty the temporary project folder {}: {e}",
                        Self::scratch_dir().display()
                    ),
                );
                return;
            }
        };
        match self.make_project(app, kind, &dir) {
            Ok(msg) => {
                Self::drop_foreign_target(&dir);
                self.scratch_project = Some(dir);
                self.scratch_made = Some(std::time::SystemTime::now());
                self.set_status(
                    app,
                    format!(
                        "{msg} It is in a temporary folder: File > Save puts it where you choose."
                    ),
                );
            }
            Err(e) => self.set_status(app, e),
        }
    }

    /// Shows `text` in the status bar the first time `key` happens (the
    /// keys seen are kept in the settings).
    pub fn first_run_hint(&mut self, app: &mut App, key: &str, text: &str) {
        if self.settings_file.is_none() {
            return;
        }
        let seen: Vec<String> = self
            .feature_setting(HINTS_SETTING)
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if seen.iter().any(|s| s == key) {
            return;
        }
        let mut seen = seen;
        seen.push(key.to_string());
        self.set_feature_setting(app, HINTS_SETTING, seen.join(","));
        // A tip is information, whatever words it uses ("errors" must not make it an error toast).
        self.set_status_as(
            app,
            crate::designer::ide::notifications::Severity::Info,
            "Tip",
            None,
            text,
        );
    }

    /// Makes the Start page again when it is open (a Getting Started item was ticked).
    pub fn refresh_start_page(&mut self, app: &mut App) {
        self.with_feature::<WelcomeFeature, _>(app, |f, ide, app| {
            if f.sheet.is_some_and(|s| app.exists(s.id())) {
                f.build(ide, app);
            }
        });
    }

    /// Whether the Start page is open (tests).
    pub fn start_page_open(&self, app: &App) -> bool {
        self.feature::<WelcomeFeature>()
            .and_then(|f| f.sheet)
            .is_some_and(|s| app.exists(s.id()))
    }
}

/// The line under a toolchain on the Start page: what it gives, or how to get what is missing.
pub fn detail_of(
    found: bool,
    wsl: bool,
    server: Option<(&'static str, bool)>,
    hint: &str,
    no_c_compiler: bool,
) -> String {
    match (found, server) {
        (false, _) => hint.to_string(),
        (true, _) if no_c_compiler => crate::lang::nim_cc::start_page_text(crate::lang::install::Platform::current()),
        (true, Some((name, true))) => format!("{name} found: completion, navigation, Outline and Problems"),
        (true, Some(("rust-analyzer", false))) => "rust-analyzer is not installed: Tools > Install rust-analyzer, or run: rustup component add rust-analyzer".to_string(),
        (true, Some((name, false))) => format!("{name} not found: highlighting only (Tools > Options > Languages)"),
        (true, None) if wsl => "Run > Select Target builds, runs, tests, debugs and profiles there".to_string(),
        (true, None) => "no language server".to_string(),
    }
}

#[cfg(test)]
mod toolchain_tests {
    use super::detail_of;

    #[test]
    fn the_start_page_says_how_to_get_a_missing_rust_analyzer() {
        let text = detail_of(true, false, Some(("rust-analyzer", false)), "", false);
        assert!(
            text.contains("Tools > Install rust-analyzer")
                && text.contains("rustup component add rust-analyzer"),
            "{text}"
        );
        assert!(detail_of(true, false, Some(("rust-analyzer", true)), "", false).contains("found"));
        assert!(
            detail_of(true, false, Some(("zls", false)), "", false)
                .contains("Tools > Options > Languages")
        );
        assert_eq!(
            detail_of(false, false, None, "Install Rust", false),
            "Install Rust"
        );
    }

    #[test]
    fn the_start_page_says_how_to_get_the_c_compiler_nim_needs() {
        let text = detail_of(true, false, Some(("nimlangserver", false)), "", true);
        assert!(
            text.contains("no C compiler") && text.contains("Tools > Install C Compiler for Nim"),
            "{text}"
        );
        // Not for a Nim that is not installed: that says how to install Nim.
        assert_eq!(
            detail_of(false, false, None, "Install Nim", true),
            "Install Nim"
        );
        // With a compiler, the server's own line.
        assert!(detail_of(true, false, Some(("nimlangserver", true)), "", false).contains("found"));
    }
}

#[cfg(test)]
mod relative_time_tests {
    use super::relative_time;

    #[test]
    fn the_last_opened_time_is_said_briefly() {
        let now = 1_000_000_000;
        assert_eq!(relative_time(now, now), "just now");
        assert_eq!(relative_time(now, now - 59), "just now");
        assert_eq!(relative_time(now, now - 60), "1 min ago");
        assert_eq!(relative_time(now, now - 45 * 60), "45 min ago");
        assert_eq!(relative_time(now, now - 2 * 3600 - 10), "2 h ago");
        assert_eq!(relative_time(now, now - 23 * 3600), "23 h ago");
        assert_eq!(relative_time(now, now - 30 * 3600), "yesterday");
        assert_eq!(relative_time(now, now - 3 * 86_400), "3 days ago");
        assert_eq!(relative_time(now, now - 14 * 86_400), "2 wk ago");
        assert_eq!(relative_time(now, now - 90 * 86_400), "3 mo ago");
        assert_eq!(relative_time(now, now - 800 * 86_400), "2 y ago");
        // A clock that went back: not negative, not a crash.
        assert_eq!(relative_time(now, now + 500), "just now");
    }
}
