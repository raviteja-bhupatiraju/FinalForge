//! Code coverage: Test > Run Tests with Coverage (Shift+Alt+U) runs the
//! project's tests measuring which lines ran (`crate::coverage`: Rust
//! with cargo-llvm-cov or the IDE's own `-C instrument-coverage` run with
//! rustup's llvm-tools; in WSL with cargo-llvm-cov there; Zig and Nim with
//! kcov in WSL or on Linux), then:
//!
//! * the editor shows covered lines green and the lines no test ran red
//!   (decoration layer `coverage`: a gutter bar, a soft background, marks
//!   on the overview ruler); Test > Show Coverage in Editor turns them off
//!   and on without running again;
//! * the Coverage page lists each file with its line (and function)
//!   coverage, the least covered first; double-click opens a file at its
//!   first uncovered line.
//!
//! Missing tools are explained with what to install (and the llvm-tools
//! component can be added from the IDE).

use std::path::{Path, PathBuf};

use super::*;
use crate::coverage::Coverage;
use crate::coverage::run::{self as cov_run, NEED_LLVM_TOOLS};
use crate::profile::sampler::StopFlag;
use ccl::extra::TextPos;
use ccl::stdctrls::{CheckBox, Label};

pub const PAGE: &str = "coverage";
pub const RUN: &str = "Test.RunWithCoverage";
pub const SHOW_MARKS: &str = "Test.ShowCoverage";
pub const CLEAR: &str = "Test.ClearCoverage";
pub const STOP: &str = "Test.StopCoverage";
pub const VIEW: &str = "Coverage.Show";
pub const LAYER: &str = "coverage";

const SET_MARKS: &str = "coverage.marks";
const GREEN: Color = Color::Rgb(46, 160, 67);
const RED: Color = Color::Rgb(207, 34, 46);

#[derive(Default)]
pub struct CoverageFeature {
    /// The last coverage measured.
    pub coverage: Option<Coverage>,
    root: Option<PathBuf>,
    stop: Option<StopFlag>,
    /// FEATB-16: the run is on the Background Tasks list.
    task: Option<super::bgtasks::TaskGuard>,
    running: bool,
    tree: Option<Handle<TreeView>>,
    summary: Option<Handle<Label>>,
    note: Option<Handle<Label>>,
    marks_box: Option<Handle<CheckBox>>,
    /// The tree rows' files (by node data).
    rows: Vec<PathBuf>,
}

impl IdeFeature for CoverageFeature {
    fn id(&self) -> &'static str {
        "coverage"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        const M: &str = "Te&st";
        vec![
            CommandSpec::new(RUN, "Run Tests with &Coverage")
                .menu(M)
                .group(15)
                .key("Shift+Alt+U"),
            CommandSpec::new(SHOW_MARKS, "Show Co&verage in Editor")
                .menu(M)
                .group(15)
                .check(),
            CommandSpec::new(CLEAR, "C&lear Coverage").menu(M).group(15),
            CommandSpec::new(STOP, "Coverage: Stop the Coverage Run"),
            CommandSpec::new(VIEW, "Co&verage").menu("&View/Tool &Windows/Anal&ysis Windows"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Coverage",
            place: PagePlace::Bottom,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let bar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[bar];
            p.ctl.set_bounds(0, 0, 800, 28);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let cbar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Cov",
            vec![
                tool(
                    "run",
                    "shield-check",
                    "Run with Coverage",
                    "Shift+Alt+U",
                    "run the tests and mark the covered lines",
                )
                .cmd(RUN),
                tool("stop", "square", "Stop", "", "stop the coverage run").cmd(STOP),
                SEP,
                tool(
                    "clear",
                    "eraser",
                    "Clear Coverage",
                    "",
                    "remove the coverage marks and numbers",
                )
                .cmd(CLEAR),
            ],
        );
        cbar.place(app, Rect::bounds(2, 0, cbar.width, 28));
        let x = 6 + cbar.width;
        let marks = app.create_control::<CheckBox>(Some(me), bar.id());
        app[marks].set_caption("Show in editor");
        app[marks].set_checked(self.marks_on(ide));
        app[marks].ctl.set_bounds(x + 6, 5, 120, 18);
        app[marks].ctl.on_click.set(move |app, sender, _| {
            let on = sender
                .downcast_ref::<CheckBox>()
                .is_some_and(|c| c.checked());
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<CoverageFeature, _>(app, me, |f, ide, app| {
                    f.set_marks(ide, app, on)
                });
            });
        });
        self.marks_box = Some(marks);
        let summary = app.create_control::<Label>(Some(me), bar.id());
        app[summary].set_caption("");
        app[summary].ctl.set_position(x + 140, 7);
        self.summary = Some(summary);
        let note = app.create_control::<Label>(Some(me), sheet.id());
        app[note].set_align(Align::Bottom);
        app[note].set_word_wrap(true);
        app[note].set_caption(empty_text());
        self.note = Some(note);
        let tree = app.create_control::<TreeView>(Some(me), sheet.id());
        app[tree].set_align(Align::Client);
        app[tree].set_read_only(true);
        app[tree].set_border_style(BorderStyle::None);
        let open = move |app: &mut App, sid: ComponentId| {
            app.defer_until_back(sid, move |app| {
                with_feature::<CoverageFeature, _>(app, me, |f, ide, app| {
                    f.open_selected(ide, app)
                });
            });
        };
        app[tree]
            .on_dbl_click
            .set(move |app, sender, _| open(app, sender.base().id()));
        app[tree].on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                open(app, sender.base().id());
            }
        });
        self.tree = Some(tree);
        let on = self.marks_on(ide);
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(SHOW_MARKS)), on);
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RUN => self.run(ide, app),
            SHOW_MARKS => {
                let on = !self.marks_on(ide);
                self.set_marks(ide, app, on);
            }
            CLEAR => {
                self.coverage = None;
                ide.clear_decoration_layer(app, LAYER);
                self.fill(ide, app);
                ide.set_status(app, "Coverage cleared.");
            }
            STOP => match &self.stop {
                Some(s) => {
                    s.stop();
                    ide.set_status(app, "Stopping the coverage run...");
                }
                None => ide.set_status(app, "No coverage run is running."),
            },
            VIEW => ide.show_page(app, PAGE),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        // FEATB-17: a measurement of the closed project (or of an IDE that closes) stops.
        if matches!(ev, IdeEvent::ProjectClosed(_) | IdeEvent::Shutdown)
            && let Some(s) = &self.stop
        {
            s.stop();
        }
        if let IdeEvent::ProjectClosed(_) = ev {
            self.coverage = None;
            ide.clear_decoration_layer(app, LAYER);
            self.fill(ide, app);
        }
    }
}

fn empty_text() -> String {
    "  No coverage yet. Test > Run Tests with Coverage (Shift+Alt+U) runs the tests and marks each line they ran (green) or not (red).\n  \
     Rust: uses cargo-llvm-cov when installed (cargo install cargo-llvm-cov), otherwise builds the tests with -C instrument-coverage and reads them with rustup's llvm-tools (rustup component add llvm-tools).\n  \
     Zig and Nim: kcov, in WSL (Run > Select Target) or on Linux. Double-click a file to open it at its first uncovered line."
        .to_string()
}

impl CoverageFeature {
    fn marks_on(&self, ide: &Ide) -> bool {
        ide.feature_setting(SET_MARKS) != Some("off")
    }

    fn set_marks(&mut self, ide: &mut Ide, app: &mut App, on: bool) {
        ide.set_feature_setting(app, SET_MARKS, if on { "" } else { "off" });
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(SHOW_MARKS)), on);
        if let Some(c) = self.marks_box
            && app[c].checked() != on
        {
            app[c].set_checked(on);
        }
        self.mark(ide, app);
        ide.set_status(
            app,
            if on {
                "Coverage is shown in the editor."
            } else {
                "Coverage is hidden in the editor (Test > Show Coverage in Editor shows it again)."
            },
        );
    }

    /// Test > Run Tests with Coverage.
    fn run(&mut self, ide: &mut Ide, app: &mut App) {
        if self.running {
            ide.set_status(
                app,
                "Coverage is being measured (Stop on the Coverage page ends it).",
            );
            return;
        }
        if ide.building {
            ide.set_status(app, "A build is running; try again when it is done.");
            return;
        }
        let Some(root) = ide.project_root.clone() else {
            ide.set_status(app, "Open a project to measure its test coverage.");
            return;
        };
        let Some(language) = crate::lang::of_project(&root) else {
            ide.set_status(app, "Coverage works for Rust, Go, Zig and Nim projects.");
            return;
        };
        let distro = ide.active_run_config().and_then(|c| c.wsl_distro());
        let lang = language.id();
        if distro.is_none()
            && lang != "rust"
            && lang != "go"
            && (cfg!(windows) || crate::coverage::find_kcov().is_none())
        {
            let text = format!(
                "Coverage of {} code uses kcov, which runs on Linux.\n\n{}\n\nOn Windows, make the run configuration's target a WSL distribution (Run > Select Target) with kcov installed there.",
                language.name(),
                crate::remote::wsl::install_hint("kcov")
            );
            app.message_dlg(
                "Run Tests with Coverage",
                &text,
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        if distro.is_none()
            && lang == "rust"
            && crate::coverage::find_cargo_llvm_cov().is_none()
            && crate::coverage::llvm_tool("llvm-cov").is_none()
        {
            self.offer_llvm_tools(ide, app);
            return;
        }
        if !ide.save_modified_docs(app) {
            return;
        }
        let cargo = crate::designer::toolchain::cargo_command();
        let stop = StopFlag::default();
        self.stop = Some(stop.clone());
        let flag = stop.clone();
        self.task = Some(super::bgtasks::register("Coverage run", move || {
            flag.stop()
        }));
        self.running = true;
        self.root = Some(root.clone());
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), true);
        ide.clear_messages(app);
        let where_ = distro
            .as_deref()
            .map(|d| format!(" in WSL {d}"))
            .unwrap_or_default();
        ide.add_message(
            app,
            format!(
                "Running the tests with coverage{where_} in {}",
                root.display()
            ),
            None,
        );
        ide.show_page(app, PAGE);
        self.set_summary(app, "Running the tests with coverage...");
        ide.set_status(app, format!("Running the tests with coverage{where_}..."));
        let (sender, me) = (app.sender(), ide.component_id());
        let s2 = sender.clone();
        let lang = lang.to_string();
        let tool_cfg = ide.settings.tool_paths(&lang).toolchain;
        std::thread::spawn(move || {
            let report = move |line: String| {
                s2.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.add_message(app, line, None));
                });
            };
            let r = match &distro {
                Some(d) => cov_run::in_wsl(d, &root, &lang, &stop, &report),
                None if lang == "rust" => cov_run::rust_local(&root, &cargo, &stop, &report),
                None => match crate::lang::by_id(&lang)
                    .and_then(|l| l.local_coverage(&root, &tool_cfg, &stop, &report))
                {
                    Some(r) => r,
                    None => {
                        Err("kcov on this machine: not supported yet (use a WSL target).".into())
                    }
                },
            };
            sender.queue(move |app| {
                with_feature::<CoverageFeature, _>(app, me, |f, ide, app| f.finished(ide, app, r));
            });
        });
    }

    fn offer_llvm_tools(&mut self, ide: &mut Ide, app: &mut App) {
        let r = app.message_dlg(
            "Run Tests with Coverage",
            &format!("{NEED_LLVM_TOOLS}\n\nAdd rustup's llvm-tools component now (rustup component add llvm-tools, in a terminal tab)?"),
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes {
            let rustup =
                crate::lang::find_on_path("rustup").unwrap_or_else(|| PathBuf::from("rustup"));
            let dir = ide.project_root.clone().unwrap_or_else(std::env::temp_dir);
            ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                t.run_program(
                    ide,
                    app,
                    "llvm-tools",
                    &rustup,
                    vec!["component".into(), "add".into(), "llvm-tools".into()],
                    (&dir, &[]),
                )
            });
            ide.set_status(app, "Adding llvm-tools in the terminal; run the tests with coverage again when it is done.");
        }
    }

    fn finished(&mut self, ide: &mut Ide, app: &mut App, r: Result<Coverage, String>) {
        self.running = false;
        self.stop = None;
        self.task = None;
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
        // The project was closed or switched meanwhile: the result is not for this one.
        if self.root != ide.project_root {
            return;
        }
        match r {
            Ok(c) => {
                let root = self.root.clone();
                self.show_coverage(ide, app, c, root.as_deref());
            }
            Err(e) => {
                ide.add_message(app, e.clone(), None);
                self.set_summary(app, "");
                if let Some(n) = self.note {
                    app[n].set_caption(format!("  {e}\n\n{}", empty_text()));
                }
                ide.set_status(app, e.clone());
                if e == NEED_LLVM_TOOLS {
                    self.offer_llvm_tools(ide, app);
                }
            }
        }
    }

    /// Shows coverage `c` (tests call it directly): the page's list and the
    /// editor's marks.
    pub fn show_coverage(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        c: Coverage,
        root: Option<&Path>,
    ) {
        if let Some(r) = root {
            self.root = Some(r.to_path_buf());
        }
        let s = format!(
            "Coverage: {:.1}% of {} lines ({} files, {}). Red lines: no test ran them.",
            c.percent(),
            c.total(),
            c.files.len(),
            c.tool
        );
        self.coverage = Some(c);
        self.fill(ide, app);
        self.mark(ide, app);
        ide.show_page(app, PAGE);
        ide.set_status(app, s);
    }

    fn set_summary(&mut self, app: &mut App, text: &str) {
        if let Some(l) = self.summary {
            app[l].set_caption(text);
        }
    }

    fn fill(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.tree else { return };
        self.rows.clear();
        app[t].items_mut().clear();
        let Some(c) = self.coverage.clone() else {
            self.set_summary(app, "");
            if let Some(n) = self.note {
                app[n].set_caption(empty_text());
            }
            ide.set_page_badge(app, PAGE, None);
            return;
        };
        let root = self.root.clone();
        let rel = |p: &Path| {
            root.as_deref().map_or_else(
                || p.display().to_string(),
                |r| crate::designer::workspace::relative(r, p),
            )
        };
        let tv = &mut app[t];
        let head = tv.items_mut().add(
            None,
            format!(
                "{:>6.1}%   all files   ({} of {} lines)",
                c.percent(),
                c.covered(),
                c.total()
            ),
        );
        if let Some(n) = tv.items_mut().get_mut(head) {
            n.bold = true;
            n.expanded = true;
            n.data = u64::MAX;
        }
        for f in c.sorted() {
            let funcs = f
                .functions
                .map(|(all, hit)| format!(", functions {hit}/{all}"))
                .unwrap_or_default();
            let bar = coverage_bar(f.percent());
            let row = tv.items_mut().add(
                Some(head),
                format!(
                    "{:>6.1}%  {bar}  {}   ({}/{} lines{funcs})",
                    f.percent(),
                    rel(&f.path),
                    f.covered(),
                    f.total()
                ),
            );
            if let Some(n) = tv.items_mut().get_mut(row) {
                n.data = self.rows.len() as u64;
                n.font_color = Some(if f.percent() >= 80.0 {
                    GREEN
                } else if f.percent() >= 50.0 {
                    Color::Rgb(154, 103, 0)
                } else {
                    RED
                });
            }
            self.rows.push(f.path.clone());
        }
        let s = format!("{:.1}% line coverage ({}) ", c.percent(), c.tool);
        self.set_summary(app, &s);
        if let Some(n) = self.note {
            app[n].set_caption("  Double-click a file (or Enter) to open it at its first uncovered line.  Green lines ran, red ones did not; Test > Show Coverage in Editor turns the marks off.");
        }
    }

    /// The editor marks (none when turned off).
    fn mark(&mut self, ide: &mut Ide, app: &mut App) {
        ide.clear_decoration_layer(app, LAYER);
        if !self.marks_on(ide) {
            return;
        }
        let Some(c) = &self.coverage else { return };
        // Tints that keep the editor's text readable on its dark or light colors.
        let dark = ide.dark_editors();
        for f in &c.files {
            let mut d = Decorations::default();
            for (line, hits) in &f.lines {
                let l = (*line as usize).saturating_sub(1);
                if *hits > 0 {
                    d.gutter.push(
                        GutterMark::new(l, GutterGlyph::Bar, GREEN)
                            .with_tooltip(format!("Covered: ran {hits} time(s) in the tests")),
                    );
                    d.backgrounds.push(LineBackground {
                        line: l,
                        color: if dark {
                            Color::Rgb(0x1F, 0x3A, 0x24)
                        } else {
                            Color::Rgb(232, 247, 235)
                        },
                    });
                } else {
                    d.gutter.push(
                        GutterMark::new(l, GutterGlyph::Bar, RED)
                            .with_tooltip("Not covered: no test ran this line"),
                    );
                    d.backgrounds.push(LineBackground {
                        line: l,
                        color: if dark {
                            Color::Rgb(0x4A, 0x23, 0x23)
                        } else {
                            Color::Rgb(253, 232, 232)
                        },
                    });
                    d.overview.push(OverviewMark {
                        line: l,
                        color: RED,
                        lane: OverviewLane::Left,
                    });
                }
            }
            ide.set_decorations(app, &f.path, LAYER, d);
        }
    }

    /// The Coverage page's rows (tests).
    pub fn rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.tree else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, d)| {
                app[t]
                    .items()
                    .get(n)
                    .map(|n| format!("{}{}", "  ".repeat(d), n.text))
            })
            .collect()
    }

    fn open_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.tree else { return };
        let Some(n) = app[t].selected() else { return };
        let data = app[t].items().get(n).map_or(u64::MAX, |n| n.data);
        let Some(path) = self.rows.get(data as usize).cloned() else {
            return;
        };
        let line = self
            .coverage
            .as_ref()
            .and_then(|c| c.file(&path))
            .and_then(|f| f.first_uncovered())
            .unwrap_or(1);
        ide.open_file(
            app,
            &path,
            Some(TextPos::new(line.saturating_sub(1) as usize, 0)),
        );
    }
}

/// `■■■■□□□□□□` for a percentage.
fn coverage_bar(pct: f64) -> String {
    let full = ((pct / 10.0).round() as usize).min(10);
    format!(
        "{}{}",
        "\u{25A0}".repeat(full),
        "\u{25A1}".repeat(10 - full)
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn bars_show_tenths() {
        assert_eq!(
            super::coverage_bar(0.0)
                .chars()
                .filter(|c| *c == '\u{25A0}')
                .count(),
            0
        );
        assert_eq!(
            super::coverage_bar(55.0)
                .chars()
                .filter(|c| *c == '\u{25A0}')
                .count(),
            6
        );
        assert_eq!(super::coverage_bar(100.0).chars().count(), 10);
    }
}
