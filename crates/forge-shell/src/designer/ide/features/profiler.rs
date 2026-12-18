//! The CPU profiler: Run > Profile (Alt+F9) builds the project optimized
//! with line tables (release, `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`
//! for Rust; Nim with `--debugger:native`; Zig's release keeps them) and
//! records it while it runs:
//!
//! * on Windows with the built-in sampler (`crate::profile::sampler`:
//!   nothing to install);
//! * in WSL (a run configuration whose target is a distribution) and on
//!   Linux with `perf` (`crate::profile::perf`), with install guidance
//!   when it is missing;
//! * Run > Profile with samply starts samply instead (it opens the Firefox
//!   Profiler itself), guiding `cargo install --locked samply` first.
//!
//! The Profiler page shows the hot functions (self and total %), the call
//! tree and a flame graph; double-click opens the source line.  The hot
//! lines get heat marks in the editor (decoration layer `profile`), with
//! their share as ghost text.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::*;
use crate::designer::build::BuildStep;
use crate::lang::Language;
use crate::profile::sampler::{self, Progress, StopFlag};
use crate::profile::{self as prof, CallNode, FlameRect, Profile, perf};
use crate::workflow::cargo::Caught;
use crate::workflow::runconfig::RunConfig;
use ccl::dashboard::flamegraph::{FlameFrame, FlameGraph};
use ccl::extra::TextPos;
use ccl::stdctrls::{CheckBox, Label};

pub const PAGE: &str = "profiler";
pub const PROFILE: &str = "Run.Profile";
pub const PROFILE_SAMPLY: &str = "Run.ProfileSamply";
pub const STOP: &str = "Run.StopProfiling";
pub const SHOW: &str = "Profiler.Show";
pub const CLEAR: &str = "Profiler.ClearMarks";
pub const LAYER: &str = "profile";

const ROW: i32 = 18;
const SET_ONLY_MINE: &str = "profiler.only_project";

/// What runs after the profiling build.
#[derive(Clone, Copy, PartialEq, Eq)]
enum With {
    Sampler,
    Samply,
}

struct Pending {
    config: Option<RunConfig>,
    dir: PathBuf,
    language: &'static dyn Language,
    caught: Caught,
    with: With,
}

#[derive(Default)]
pub struct ProfilerFeature {
    /// The last profile and the project it belongs to.
    pub profile: Option<Profile>,
    root: Option<PathBuf>,
    pending: Option<Pending>,
    /// The program of the pending profile is being looked up (the lookup's number, see `lookups`).
    exe_lookup: Option<u64>,
    lookups: u64,
    stop: Option<StopFlag>,
    recording: bool,
    /// The project a running recording belongs to (its result is dropped in another one).
    recording_root: Option<PathBuf>,
    hot: Vec<prof::HotFunction>,
    tree_frames: Vec<Option<u32>>,
    summary: Option<Handle<Label>>,
    empty: Option<Handle<Label>>,
    hot_tree: Option<Handle<TreeView>>,
    call_tree: Option<Handle<TreeView>>,
    flame_box: Option<Handle<FlameGraph>>,
    /// The functions of the flame graph's frames, by their tags.
    flame_names: Vec<String>,
    flame_frames: Vec<Option<u32>>,
    only_mine: Option<Handle<CheckBox>>,
    body: Option<Handle<Panel>>,
}

impl IdeFeature for ProfilerFeature {
    fn id(&self) -> &'static str {
        "profiler"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(PROFILE, "Pro&file")
                .menu("&Run")
                .group(25)
                .key("Alt+F9")
                .tool(
                    "gauge",
                    "Profile: build optimized and see where the time goes",
                ),
            CommandSpec::new(PROFILE_SAMPLY, "Profile with sa&mply")
                .menu("&Run")
                .group(25),
            CommandSpec::new(STOP, "Stop Profi&ling")
                .menu("&Run")
                .group(25),
            CommandSpec::new(SHOW, "Pro&filer").menu("&View/Tool &Windows/Anal&ysis Windows"),
            CommandSpec::new(CLEAR, "Profiler: Clear the Hot-Line Marks"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Profiler",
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
        let pbar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Prof",
            vec![
                tool(
                    "profile",
                    "gauge",
                    "Profile",
                    "Alt+F9",
                    "run the program under the profiler",
                )
                .cmd(PROFILE),
                tool("stop", "square", "Stop", "", "stop the profiling run").cmd(STOP),
                SEP,
                tool(
                    "samply",
                    "activity",
                    "Profile with samply",
                    "",
                    "record a profile with samply and open it in its viewer",
                )
                .cmd(PROFILE_SAMPLY),
            ],
        );
        pbar.place(app, Rect::bounds(2, 0, pbar.width, 28));
        let x = 6 + pbar.width;
        let only = app.create_control::<CheckBox>(Some(me), bar.id());
        app[only].set_caption("Project code only");
        app[only].set_checked(ide.feature_setting(SET_ONLY_MINE) == Some("true"));
        app[only].ctl.set_bounds(x + 6, 5, 140, 18);
        app[only]
            .ctl
            .set_hint("Hide std, the runtime and dependencies in the hot list");
        app[only].ctl.set_show_hint(true);
        app[only].ctl.on_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                    let on = f.only_mine.is_some_and(|c| app[c].checked());
                    ide.set_feature_setting(app, SET_ONLY_MINE, if on { "true" } else { "" });
                    f.fill(ide, app);
                });
            });
        });
        self.only_mine = Some(only);
        let summary = app.create_control::<Label>(Some(me), bar.id());
        app[summary].set_caption("");
        app[summary].ctl.set_position(x + 160, 7);
        self.summary = Some(summary);

        let empty = app.create_control::<Label>(Some(me), sheet.id());
        app[empty].set_align(Align::Client);
        app[empty].set_word_wrap(true);
        app[empty].set_caption(empty_text());
        self.empty = Some(empty);

        let body = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[body];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_visible(false);
        }
        self.body = Some(body);
        // The flame graph along the bottom (full width), the hot functions
        // left and the call tree right above it.
        let pb = app.create_control::<FlameGraph>(Some(me), body.id());
        {
            let b = &mut app[pb];
            b.ctl.set_bounds(0, 0, 800, 5 * ROW);
            b.ctl.set_align(Align::Bottom);
            b.ctl.set_hint("Flame graph: callers below, callees above, width = share of the samples. Click selects a function; double-click opens it; Ctrl+click zooms in, right-click zooms out.");
            b.ctl.set_show_hint(true);
            b.set_row_height(ROW);
            b.set_value_format("#,##0");
            b.set_empty_text("The flame graph of the last profile shows here.");
            b.set_zoom_on_dbl_click(false);
            b.on_frame_click.set(move |app, sender, a| {
                let (tag, percent) = (a.tag, a.percent);
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                        f.flame_click(ide, app, tag, percent)
                    });
                });
            });
            b.on_frame_dbl_click.set(move |app, sender, a| {
                let tag = a.tag;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                        f.open_flame_frame(ide, app, tag)
                    });
                });
            });
        }
        self.flame_box = Some(pb);
        let hot = app.create_control::<TreeView>(Some(me), body.id());
        app[hot].set_align(Align::Left);
        app[hot].ctl.set_width(440);
        app[hot].set_read_only(true);
        app[hot].set_border_style(BorderStyle::None);
        let sp = app.create_control::<Splitter>(Some(me), body.id());
        app[sp].set_align(Align::Left);
        app[sp].set_left(441);
        let calls = app.create_control::<TreeView>(Some(me), body.id());
        app[calls].set_align(Align::Client);
        app[calls].set_read_only(true);
        app[calls].set_border_style(BorderStyle::None);
        for (t, hot_list) in [(hot, true), (calls, false)] {
            app[t].on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                        f.open_row(ide, app, hot_list)
                    });
                });
            });
            app[t].on_key_down.set(move |app, sender, a| {
                if a.key == Some(VirtualKey::RETURN) {
                    a.key = None;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                            f.open_row(ide, app, hot_list)
                        });
                    });
                }
            });
        }
        self.hot_tree = Some(hot);
        self.call_tree = Some(calls);
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            PROFILE => self.profile(ide, app, With::Sampler),
            PROFILE_SAMPLY => self.profile(ide, app, With::Samply),
            STOP => {
                if let Some(s) = &self.stop {
                    s.stop();
                    ide.set_status(app, "Stopping the profiled program; the profile follows.");
                } else if self.pending.take().is_some() {
                    self.exe_lookup = None;
                    if let Some(j) = ide.build_job.as_ref() {
                        j.kill();
                    }
                    ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
                    ide.set_status(app, "Profiling stopped.");
                } else {
                    ide.set_status(app, "Nothing is being profiled.");
                }
            }
            SHOW => ide.show_page(app, PAGE),
            CLEAR => {
                ide.clear_decoration_layer(app, LAYER);
                ide.set_status(
                    app,
                    "The hot-line marks are cleared (Run > Profile makes new ones).",
                );
            }
            _ => {}
        }
    }

    /// The profile is of the old project's program: the page returns to its empty text and the
    /// heat marks leave the editors.
    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Switched {
            // A recording of the old project ends now (FEATB-06).
            if let Some(s) = &self.stop {
                s.stop();
            }
            self.pending = None;
        }
        if change != ProjectChange::Switched || self.profile.is_none() {
            return;
        }
        self.profile = None;
        self.root = None;
        self.hot.clear();
        self.tree_frames.clear();
        self.flame_names.clear();
        self.flame_frames.clear();
        if let Some(b) = self.flame_box {
            app[b].set_root(None);
        }
        for t in [self.hot_tree, self.call_tree].into_iter().flatten() {
            app[t].items_mut().clear();
        }
        if let (Some(e), Some(b)) = (self.empty, self.body) {
            app[e].ctl.set_visible(true);
            app[b].ctl.set_visible(false);
        }
        ide.clear_decoration_layer(app, LAYER);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if let IdeEvent::BuildFinished { success } = ev {
            self.build_finished(ide, app, *success);
        }
        if matches!(ev, IdeEvent::Shutdown)
            && let Some(s) = &self.stop
        {
            s.stop();
        }
    }
}

pub fn empty_text() -> String {
    let how = if sampler::available() {
        "On Windows the built-in sampler records it (nothing to install)."
    } else {
        "On Linux, perf records it (Arch: sudo pacman -S perf; Fedora: sudo dnf install perf; Debian: sudo apt install linux-perf; Ubuntu: sudo apt install linux-tools-generic)."
    };
    format!(
        "  No profile yet.\n\n  Run > Profile (Alt+F9) builds the project optimized with line tables and samples it every few milliseconds while it runs; \
         then this page lists the hot functions (self and total time), the call tree and a flame graph, and the editor marks the hot lines.\n\n  {how}\n  \
         A run configuration whose target is WSL (Run > Select Target) is profiled there with perf.\n  Run > Profile with samply uses samply instead (cargo install --locked samply), \
         which opens the Firefox Profiler."
    )
}

/// The flame graph's frames for a call tree: children alphabetical, those under 0.2% left out
/// (their time stays in the parent's own), each tagged with its place in `names`.
pub fn flame_frame(n: &CallNode, all: u64, names: &mut Vec<String>) -> FlameFrame {
    flame_frame_tagged(n, all, &mut |n| {
        let tag = names.len();
        names.push(n.function.clone());
        tag as i64
    })
}

fn flame_frame_tagged(
    n: &CallNode,
    all: u64,
    add: &mut impl FnMut(&CallNode) -> i64,
) -> FlameFrame {
    let tag = add(n);
    let mut kids: Vec<&CallNode> = n
        .children
        .iter()
        .filter(|c| c.total as f64 / all.max(1) as f64 >= 0.002)
        .collect();
    kids.sort_by(|a, b| a.function.cmp(&b.function));
    let children = kids
        .into_iter()
        .map(|c| flame_frame_tagged(c, all, add))
        .collect();
    // A warm color per function, stable between profiles.
    let hash = n
        .function
        .bytes()
        .fold(5381u32, |a, b| a.wrapping_mul(33) ^ b as u32);
    FlameFrame::with_total(short_name(&n.function), n.total as f64, children)
        .color_key(hash | 1)
        .tag(tag)
}

/// `std::collections::hash::map::HashMap<K,V>::insert` as `HashMap<K,V>::insert`.
pub fn short_name(f: &str) -> String {
    let base = f.split('<').next().unwrap_or(f);
    let parts: Vec<&str> = base.split("::").collect();
    if parts.len() <= 2 {
        return f.to_string();
    }
    let keep = &parts[parts.len() - 2..];
    let tail = &f[base.len()..];
    format!("{}{}", keep.join("::"), tail)
}

impl ProfilerFeature {
    /// Run > Profile: build optimized with line tables, then record.
    fn profile(&mut self, ide: &mut Ide, app: &mut App, with: With) {
        if self.recording || self.pending.is_some() {
            ide.set_status(
                app,
                "A program is being profiled (Run > Stop Profiling stops it).",
            );
            return;
        }
        if ide.building {
            ide.set_status(
                app,
                "A build is running; profile when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        let config = ide.active_run_config();
        if with == With::Sampler
            && let Some(c) = config.clone().filter(|c| c.wsl_distro().is_some())
        {
            ide.show_page(app, PAGE);
            ide.with_feature::<super::wsl::WslFeature, _>(app, |w, ide, app| {
                w.build_for(ide, app, c, super::wsl::After::Profile)
            });
            return;
        }
        if with == With::Samply && prof::find_samply().is_none() {
            let r = app.message_dlg(
                "Profile with samply",
                "samply is not installed. It is a sampling profiler for Windows, Linux and macOS that opens its results in the Firefox Profiler.\n\nInstall it now with cargo install --locked samply (in a terminal tab)?\n\n(Run > Profile needs nothing installed on Windows: it uses the built-in sampler.)",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r == ModalResult::Yes {
                ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_cargo(
                        ide,
                        app,
                        "install samply",
                        vec!["install".into(), "--locked".into(), "samply".into()],
                        None,
                    )
                });
            }
            return;
        }
        let Some(dir) = ide.project_root.clone() else {
            ide.set_status(app, "Open a project to profile it.");
            return;
        };
        let Some(language) = crate::lang::of_project(&dir) else {
            ide.set_status(app, "Profiling needs a Rust, Nim or Zig project.");
            return;
        };
        if with == With::Sampler
            && !sampler::available()
            && crate::lang::find_on_path("perf").is_none()
        {
            app.message_dlg(
                "Profile",
                &format!(
                    "Profiling here needs perf.\n\n{}",
                    crate::remote::wsl::install_hint("perf")
                ),
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        let Some(program) = ide.toolchain_of(language) else {
            ide.toolchain_missing(app, language, false);
            return;
        };
        let caught = Caught::default();
        let (step, shown) = if language.id() == "rust" {
            let mut c = config.clone().unwrap_or_else(|| RunConfig::new("profile"));
            c.profile = "release".into();
            let args = c.cargo_build_args("release");
            let shown = crate::workflow::command_line(
                "cargo",
                &args[..1]
                    .iter()
                    .cloned()
                    .chain(args[3..].iter().cloned())
                    .collect::<Vec<_>>(),
            );
            (
                crate::workflow::cargo::json_step(
                    &program,
                    args,
                    &dir,
                    prof::profiling_env(),
                    c.wanted(),
                    &caught,
                    false,
                ),
                shown,
            )
        } else {
            let mut line = language.build_command_line("release");
            if language.id() == "nim" {
                line.push_str(" --debugger:native");
            }
            let mut args = split_args(&line);
            if !args.is_empty() {
                args.remove(0);
            }
            (
                BuildStep::run(&program, &args, &dir, crate::lang::parse_build_line),
                line,
            )
        };
        ide.show_page(app, PAGE);
        let what = "the build for profiling (optimized, with line tables)";
        if ide.run_steps_in_messages(app, &dir, what, &shown, vec![step]) {
            ide.build_tool = language.toolchain().map_or("the build", |t| t.program());
            self.pending = Some(Pending {
                config,
                dir,
                language,
                caught,
                with,
            });
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), true);
        }
    }

    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        // Another build ending while the program is looked up is not ours.
        if self.exe_lookup.is_some() {
            return;
        }
        let Some(p) = self.pending.take() else { return };
        if !success {
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
            ide.set_status(
                app,
                "The build for profiling failed: Problems lists the errors.",
            );
            return;
        }
        if let Some(exe) = p.caught.executable() {
            self.launch_built(ide, app, p, Some(exe));
            return;
        }
        // The build did not name it: guessed off the UI thread (`cargo metadata` can take seconds); Stop still
        // cancels it, since the profile stays pending meanwhile.
        self.lookups += 1;
        let (lookup, me, dir, language) =
            (self.lookups, ide.component_id(), p.dir.clone(), p.language);
        self.exe_lookup = Some(lookup);
        self.pending = Some(p);
        ide.set_status(app, "Profiling: finding the program...");
        ccl::par::spawn_ui(
            app,
            "profile-exe",
            move || super::debug::guess_executable(&dir, language),
            move |app, exe| {
                with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| {
                    f.exe_guessed(ide, app, lookup, exe)
                });
            },
        );
    }

    /// The program lookup of [`Self::build_finished`] answered: profile it, unless profiling was stopped meanwhile.
    fn exe_guessed(&mut self, ide: &mut Ide, app: &mut App, lookup: u64, exe: Option<PathBuf>) {
        if self.exe_lookup != Some(lookup) {
            return;
        }
        self.exe_lookup = None;
        let Some(p) = self.pending.take() else { return };
        self.launch_built(ide, app, p, exe);
    }

    /// Records the program the profiling build made (`exe`, when found).
    fn launch_built(&mut self, ide: &mut Ide, app: &mut App, p: Pending, exe: Option<PathBuf>) {
        let Some(exe) = exe.filter(|e| e.is_file()) else {
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
            ide.set_status(app, "Built, but there is no program to profile (a library? profile a binary or example run configuration).");
            return;
        };
        let launch = p.config.as_ref().map(|c| c.launch(&p.dir));
        let args = launch
            .as_ref()
            .map(|l| l.args.clone())
            .unwrap_or_else(|| split_args(&ide.settings.run_parameters));
        let cwd = launch
            .as_ref()
            .map(|l| l.cwd.clone())
            .unwrap_or_else(|| p.dir.clone());
        let env = launch.map(|l| l.env).unwrap_or_default();
        if p.with == With::Samply {
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
            let samply = prof::find_samply().unwrap_or_else(|| PathBuf::from("samply"));
            let mut a = vec!["record".to_string(), exe.to_string_lossy().into_owned()];
            a.extend(args);
            let label = exe
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                t.run_program(
                    ide,
                    app,
                    &format!("samply {label}"),
                    &samply,
                    a,
                    (&cwd, &env),
                )
            });
            ide.set_status(app, "samply records the program in the terminal and opens the Firefox Profiler when it ends.");
            return;
        }
        self.root = Some(p.dir.clone());
        self.start_recording(ide, app, move |stop, progress| {
            if sampler::available() {
                sampler::record(&exe, &args, &cwd, &env, &stop, &progress)
            } else {
                record_perf_local(&exe, &args, &cwd, &env, &stop, &*progress)
            }
        });
    }

    /// Records on a worker thread with `record`; the profile comes back to
    /// the page.
    fn start_recording(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        record: impl FnOnce(StopFlag, Box<dyn Fn(Progress) + Send>) -> Result<Profile, String>
        + Send
        + 'static,
    ) {
        // A second recording would take over the stop flag of the first (which could then no
        // longer be stopped) and clear `recording` when either ended.
        if self.recording {
            ide.set_status(
                app,
                "A program is being profiled (Run > Stop Profiling stops it).",
            );
            return;
        }
        let stop = StopFlag::default();
        self.stop = Some(stop.clone());
        self.recording = true;
        self.recording_root = ide.project_root.clone();
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), true);
        ide.set_status(
            app,
            "Profiling: the program runs; Run > Stop Profiling ends it early.",
        );
        self.set_summary(app, "Recording...");
        let (sender, me) = (app.sender(), ide.component_id());
        let s2 = sender.clone();
        let progress: Box<dyn Fn(Progress) + Send> = Box::new(move |p| {
            let text = match p {
                Progress::Samples(n) => format!("Recording... {n} samples"),
                Progress::Phase(t) => t.to_string(),
                _ => return,
            };
            s2.queue(move |app| {
                with_feature::<ProfilerFeature, _>(app, me, |f, _ide, app| {
                    f.set_summary(app, &text)
                });
            });
        });
        // Listed under Background Tasks while it records (FEATB-06); Cancel is the stop.
        let flag = stop.clone();
        let task = super::bgtasks::register("Profiling", move || flag.stop());
        std::thread::spawn(move || {
            let r = record(stop, progress);
            drop(task);
            sender.queue(move |app| {
                with_feature::<ProfilerFeature, _>(app, me, |f, ide, app| f.recorded(ide, app, r));
            });
        });
    }

    /// A program built in WSL (`exe`, a Linux path) recorded with perf
    /// there (`features/wsl.rs` builds it).
    pub fn record_in_wsl(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        distro: &str,
        exe: &str,
        dir: &Path,
        config: &RunConfig,
    ) {
        self.root = Some(dir.to_path_buf());
        let map = crate::remote::PathMap::new(distro);
        let l = config.launch(dir);
        let cwd = map.remote(&l.cwd);
        let (d, exe, args, env) = (distro.to_string(), exe.to_string(), l.args, l.env);
        ide.show_page(app, PAGE);
        self.start_recording(ide, app, move |stop, _| {
            record_perf_wsl(&d, &cwd, &exe, &args, &env, &stop)
        });
    }

    fn recorded(&mut self, ide: &mut Ide, app: &mut App, r: Result<Profile, String>) {
        self.recording = false;
        self.stop = None;
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
        // The project changed while recording: the result is not of this one (FEATB-06).
        if self.recording_root.take() != ide.project_root {
            return;
        }
        match r {
            Ok(p) => {
                let s = format!(
                    "Profiled: {}. The hot lines are marked in the editor.",
                    p.summary()
                );
                self.show_profile(ide, app, p, None);
                ide.set_status(app, s);
            }
            Err(e) => {
                self.set_summary(app, "");
                if let Some(l) = self.empty {
                    app[l].set_caption(format!("  {e}\n\n{}", empty_text()));
                }
                ide.show_page(app, PAGE);
                ide.set_status(app, e);
            }
        }
    }

    fn set_summary(&mut self, app: &mut App, text: &str) {
        if let Some(l) = self.summary {
            app[l].set_caption(text);
        }
    }

    /// Shows `p` (tests call it with a profile of their own): the page's
    /// lists and flame graph, the editor's heat marks.
    pub fn show_profile(&mut self, ide: &mut Ide, app: &mut App, p: Profile, root: Option<&Path>) {
        if let Some(r) = root {
            self.root = Some(r.to_path_buf());
        }
        if self.root.is_none() {
            self.root = ide.project_root.clone();
        }
        // The project's files spelled as the project is (a PDB may hold the
        // long form of a short folder name).
        let mut p = p;
        if let Some(r) = self.root.clone() {
            let mut seen: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
            for f in &mut p.frames {
                if let Some(file) = f.file.clone() {
                    let m = seen
                        .entry(file.clone())
                        .or_insert_with(|| crate::coverage::rebase(&file, &r))
                        .clone();
                    if let Some(m) = m {
                        f.file = Some(m);
                    }
                }
            }
        }
        self.profile = Some(p);
        self.fill(ide, app);
        self.mark_lines(ide, app);
        ide.show_page(app, PAGE);
    }

    /// The rows of the hot list (tests).
    pub fn hot_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.hot_tree else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, _)| app[t].items().get(n).map(|n| n.text.clone()))
            .collect()
    }

    /// The rows of the call tree, indented by depth (tests).
    pub fn call_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.call_tree else {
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

    /// The number of frames the flame graph control shows (tests).
    pub fn flame_frame_count(&self, app: &App) -> usize {
        self.flame_box.map_or(0, |b| app[b].frame_count())
    }

    /// The flame graph's rectangles (tests).
    pub fn flame_rects(&self) -> Vec<FlameRect> {
        self.profile
            .as_ref()
            .map(|p| p.flame(0.002))
            .unwrap_or_default()
    }

    fn fill(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(p) = self.profile.clone() else {
            return;
        };
        let root = self.root.clone();
        let only = self.only_mine.is_some_and(|c| app[c].checked());
        if let (Some(e), Some(b)) = (self.empty, self.body) {
            app[e].ctl.set_visible(false);
            app[b].ctl.set_visible(true);
        }
        self.set_summary(app, &p.summary());
        let mine = |f: &prof::HotFunction| {
            root.as_deref().is_some_and(|r| {
                f.file
                    .as_deref()
                    .is_some_and(|x| crate::debug::adapters::is_inside(x, r))
            })
        };
        self.hot = p
            .hot_functions()
            .into_iter()
            .filter(|h| !only || mine(h))
            .take(400)
            .collect();
        if let Some(t) = self.hot_tree {
            let rel = |x: &Path| {
                root.as_deref().map_or_else(
                    || x.display().to_string(),
                    |r| crate::designer::workspace::relative(r, x),
                )
            };
            let tv = &mut app[t];
            tv.items_mut().clear();
            let head = tv.items_mut().add(
                None,
                "  Self      Total     Function   (double-click: its source line)".to_string(),
            );
            if let Some(n) = tv.items_mut().get_mut(head) {
                n.bold = true;
                n.data = u64::MAX;
            }
            for (i, h) in self.hot.iter().enumerate() {
                let at = h
                    .file
                    .as_deref()
                    .map(|f| format!("   {}:{}", rel(f), h.line))
                    .unwrap_or_else(|| format!("   [{}]", h.module));
                let row = tv.items_mut().add(
                    None,
                    format!(
                        "{:>6.1}%   {:>6.1}%   {}{at}",
                        p.percent(h.self_samples),
                        p.percent(h.total_samples),
                        h.function
                    ),
                );
                if let Some(n) = tv.items_mut().get_mut(row) {
                    n.data = i as u64;
                    if mine(h) {
                        n.bold = true;
                    }
                }
            }
        }
        // The call tree: the hottest paths open.
        let tree = p.call_tree();
        self.tree_frames.clear();
        if let Some(t) = self.call_tree {
            let tv = &mut app[t];
            tv.items_mut().clear();
            fn add(
                tv: &mut TreeView,
                parent: Option<NodeId>,
                n: &CallNode,
                all: u64,
                depth: usize,
                frames: &mut Vec<Option<u32>>,
            ) {
                let pct = if all == 0 {
                    0.0
                } else {
                    n.total as f64 * 100.0 / all as f64
                };
                if depth > 0 && pct < 0.5 {
                    return;
                }
                let own = if n.self_samples > 0 {
                    format!(
                        "  (self {:.1}%)",
                        if all == 0 {
                            0.0
                        } else {
                            n.self_samples as f64 * 100.0 / all as f64
                        }
                    )
                } else {
                    String::new()
                };
                let id = tv
                    .items_mut()
                    .add(parent, format!("{pct:>5.1}%  {}{own}", n.function));
                if let Some(x) = tv.items_mut().get_mut(id) {
                    x.data = frames.len() as u64;
                    x.expanded = depth < 6 && pct >= 10.0;
                }
                frames.push(n.frame);
                if depth > 60 {
                    return;
                }
                for c in &n.children {
                    add(tv, Some(id), c, all, depth + 1, frames);
                }
            }
            add(tv, None, &tree, tree.total, 0, &mut self.tree_frames);
        }
        // FEATB-26: the same call tree feeds the flame graph.
        let mut names = Vec::new();
        let mut frames = Vec::new();
        let root = (tree.total > 0).then(|| {
            flame_frame_tagged(&tree, tree.total, &mut |n| {
                let tag = names.len();
                names.push(n.function.clone());
                frames.push(n.frame);
                tag as i64
            })
        });
        self.flame_names = names;
        self.flame_frames = frames;
        if let Some(b) = self.flame_box {
            app[b].set_root(root);
        }
        ide.set_page_badge(app, PAGE, None);
    }

    /// Heat marks on the hot lines of the project's files.
    fn mark_lines(&mut self, ide: &mut Ide, app: &mut App) {
        ide.clear_decoration_layer(app, LAYER);
        let Some(p) = &self.profile else { return };
        let mut by_file: HashMap<PathBuf, Decorations> = HashMap::new();
        let dark = ide.dark_editors();
        for (file, line, n) in p.hot_lines() {
            let pct = p.percent(n);
            if pct < 0.5 || line == 0 || !file.is_file() {
                continue;
            }
            let heat = (pct / 20.0).min(1.0);
            let color = Color::Rgb(
                240,
                (200.0 - heat * 170.0) as u8,
                (60.0 - heat * 40.0) as u8,
            );
            let d = by_file.entry(file).or_default();
            let l = line as usize - 1;
            d.gutter.push(
                GutterMark::new(l, GutterGlyph::Square, color).with_tooltip(format!(
                    "Profile: {pct:.1}% of the samples ran this line ({n})"
                )),
            );
            if pct >= 2.0 {
                let mut g = GhostText::new(l, format!("   \u{1F525} {pct:.1}%"));
                g.color = Some(Color::Rgb(200, 90, 20));
                d.ghost.push(g);
            }
            if pct >= 5.0 {
                d.backgrounds.push(LineBackground {
                    line: l,
                    color: if dark {
                        Color::Rgb(0x4A, 0x3B, 0x12)
                    } else {
                        Color::Rgb(255, 238, 220)
                    },
                });
            }
            d.overview.push(OverviewMark {
                line: l,
                color,
                lane: OverviewLane::Right,
            });
        }
        for (f, d) in by_file {
            ide.set_decorations(app, &f, LAYER, d);
        }
    }

    fn open_row(&mut self, ide: &mut Ide, app: &mut App, hot_list: bool) {
        let t = if hot_list {
            self.hot_tree
        } else {
            self.call_tree
        };
        let Some(t) = t else { return };
        let Some(n) = app[t].selected() else { return };
        let data = app[t].items().get(n).map_or(u64::MAX, |n| n.data);
        let target = if hot_list {
            self.hot
                .get(data as usize)
                .map(|h| (h.function.clone(), h.file.clone(), h.line))
        } else {
            let frame = self.tree_frames.get(data as usize).copied().flatten();
            frame.and_then(|i| {
                self.profile
                    .as_ref()
                    .and_then(|p| p.frames.get(i as usize))
                    .map(|f| (f.function.clone(), f.file.clone(), f.line))
            })
        };
        self.open_target(ide, app, target);
    }

    fn open_target(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        target: Option<(String, Option<PathBuf>, u32)>,
    ) {
        match target {
            Some((_, Some(f), line)) if f.is_file() => {
                ide.open_file(app, &f, Some(TextPos::new(line.saturating_sub(1) as usize, 0)));
            }
            Some((name, _, _)) => ide.set_status(app, format!("{name} has no source file here (std, the runtime or a library without line tables).")),
            None => {}
        }
    }

    /// A click on the flame graph's frame `tag`: says its share.
    pub fn flame_click(&mut self, ide: &mut Ide, app: &mut App, tag: i64, percent: f64) {
        if let Some(name) = usize::try_from(tag)
            .ok()
            .and_then(|t| self.flame_names.get(t))
        {
            ide.set_status(
                app,
                format!("{name}: {percent:.1}% of the samples (double-click opens it)."),
            );
        }
    }

    fn open_flame_frame(&mut self, ide: &mut Ide, app: &mut App, tag: i64) {
        let target = usize::try_from(tag)
            .ok()
            .and_then(|t| self.flame_frames.get(t))
            .copied()
            .flatten()
            .and_then(|id| self.profile.as_ref()?.frames.get(id as usize))
            .map(|f| (f.function.clone(), f.file.clone(), f.line));
        self.open_target(ide, app, target);
    }
}

/// Records `exe` with perf on this (Linux) machine.
pub fn record_perf_local(
    exe: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(String, String)],
    stop: &StopFlag,
    progress: &dyn Fn(Progress),
) -> Result<Profile, String> {
    // One file per recording: two profiles at once must not share (or overwrite) one.
    static RECORDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let data = crate::tempdirs::system_temp_dir().join(format!(
        "final-forge-perf-{}-{}.data",
        std::process::id(),
        RECORDING.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let data_s = data.to_string_lossy().into_owned();
    let mut rec = std::process::Command::new("perf");
    rec.args(perf::record_args(&data_s, &exe.to_string_lossy(), args))
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (k, v) in env {
        rec.env(k, v);
    }
    // Its own process group: Stop reaches the program perf started too (FEATB-06).
    crate::workflow::process_tree::prepare(&mut rec);
    let started = std::time::Instant::now();
    let mut child = rec.spawn().map_err(|e| {
        format!(
            "Could not start perf: {e}. {}",
            crate::remote::wsl::install_hint("perf")
        )
    })?;
    let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
    // The pipes are read while perf runs: a program that writes more than a
    // pipe holds would otherwise wait for a reader, and perf with it.
    let drain = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            if let Some(mut r) = pipe {
                let _ = r.read_to_end(&mut v);
            }
            v
        })
    };
    let out_reader = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    let err_reader = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    // A recording larger than this is stopped like a Stop (the stack data adds up).
    const MAX_DATA: u64 = 2 << 30;
    let mut asked: Option<std::time::Instant> = None;
    let mut too_big = false;
    loop {
        if asked.is_none() {
            if !too_big && std::fs::metadata(&data).is_ok_and(|m| m.len() > MAX_DATA) {
                too_big = true;
            }
            if stop.stopped() || too_big {
                // SIGINT lets perf write perf.data and end the program it started.
                tree.interrupt();
                asked = Some(std::time::Instant::now());
            }
        } else if asked.is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(3)) {
            tree.kill();
            let _ = child.kill();
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            // The child can't be polled: stop it and reap it rather than loop forever.
            Err(_) => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // What the program left running ends with the recording.
    drop(tree);
    let (rec_stdout, rec_stderr) = (
        out_reader.join().unwrap_or_default(),
        err_reader.join().unwrap_or_default(),
    );
    progress(Progress::Phase("Reading the samples..."));
    // The text is read as it comes, never held whole; Stop ends the reading too.
    let mut script = std::process::Command::new("perf");
    script
        .args(perf::script_args(&data_s))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let map = |f: &str| PathBuf::from(f);
    let parsed = script.spawn().map_err(|e| e.to_string()).map(|mut sc| {
        let mut parser = perf::ScriptParser::new(&map);
        if let Some(out) = sc.stdout.take() {
            use std::io::BufRead;
            let mut lines = std::io::BufReader::new(out).split(b'\n');
            // Stop already ended the recording: only a Stop pressed now ends the reading.
            let stopped_before = stop.stopped();
            let mut n = 0u32;
            while let Some(Ok(l)) = lines.next() {
                parser.line(&String::from_utf8_lossy(&l));
                n += 1;
                if n.is_multiple_of(1000) && !stopped_before && stop.stopped() {
                    let _ = sc.kill();
                    break;
                }
            }
        }
        let _ = sc.wait();
        parser.finish()
    });
    // Removed on every path (a failed `perf script` must not leave the recording behind).
    let _ = std::fs::remove_file(&data);
    let mut p = parsed?;
    if p.is_empty() {
        return Err(format!(
            "perf recorded no samples. {}",
            String::from_utf8_lossy(&rec_stderr)
                .lines()
                .last()
                .unwrap_or_default()
        ));
    }
    p.program = exe.display().to_string();
    if p.duration.is_zero() {
        p.duration = started.elapsed();
    }
    if too_big {
        p.output.push_str("(recording stopped at 2 GiB)\n");
    }
    p.output
        .extend(String::from_utf8_lossy(&rec_stdout).chars().take(64 * 1024));
    Ok(p)
}

/// Records `exe` (a Linux path) with perf inside WSL `distro`.
pub fn record_perf_wsl(
    distro: &str,
    cwd: &str,
    exe: &str,
    args: &[String],
    env: &[(String, String)],
    stop: &StopFlag,
) -> Result<Profile, String> {
    use crate::remote::wsl;
    const MARK: &str = "===RS-PERF-SCRIPT===";
    // One file per recording, as the local one does.
    static WSL_RECORDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let data = format!(
        "/tmp/final-forge-perf-{}-{}.data",
        std::process::id(),
        WSL_RECORDING.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    // The files go when the shell ends, however it ends (FEATB-06).
    let mut script = format!(
        "trap 'rm -f {} {}' EXIT; command -v perf >/dev/null 2>&1 || {{ echo RS-NO-PERF; exit 3; }}; ",
        wsl::sh_quote(&data),
        wsl::sh_quote(&format!("{data}.out"))
    );
    wsl::export_env(&mut script, env);
    script.push_str(&format!(
        "{} > {} 2>&1; ",
        wsl::sh_line("perf", &perf::record_args(&data, exe, args)),
        wsl::sh_quote(&format!("{data}.out"))
    ));
    script.push_str(&format!(
        "echo {MARK}; {} 2>/dev/null; rm -f {} {}",
        wsl::sh_line("perf", &perf::script_args(&data)),
        wsl::sh_quote(&data),
        wsl::sh_quote(&format!("{data}.out"))
    ));
    let wsl_exe = wsl::wsl_exe().ok_or("WSL is not installed.")?;
    let mut cmd = std::process::Command::new(wsl_exe);
    cmd.args(wsl::script_args(distro, Some(cwd), &script))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let started = std::time::Instant::now();
    let child = cmd
        .spawn()
        .map_err(|e| format!("Could not start wsl.exe: {e}"))?;
    let child = std::sync::Arc::new(std::sync::Mutex::new(Some(child)));
    // Stop: perf is interrupted inside the distribution (it writes its data and ends the
    // program), then wsl.exe is ended if it is still there after a few seconds.
    let (c2, s2) = (child.clone(), stop.clone());
    let (distro2, data2) = (distro.to_string(), data.clone());
    std::thread::spawn(move || {
        let mut asked: Option<std::time::Instant> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let Ok(mut g) = c2.lock() else { return };
            match g.as_mut() {
                None => return,
                Some(c) if s2.stopped() => match asked {
                    None => {
                        asked = Some(std::time::Instant::now());
                        if let Some(w) = wsl::wsl_exe() {
                            let mut k = std::process::Command::new(w);
                            k.args(wsl::script_args(
                                &distro2,
                                None,
                                // Anchored: the shell whose command line holds the same path stays.
                                &format!(
                                    "pkill -INT -f {}",
                                    wsl::sh_quote(&format!("^perf record .* -o {data2} "))
                                ),
                            ))
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null());
                            crate::workflow::hide_console(&mut k);
                            let _ = k.spawn().map(|mut k| {
                                std::thread::spawn(move || {
                                    let _ = k.wait();
                                })
                            });
                        } else {
                            let _ = c.kill();
                            return;
                        }
                    }
                    Some(t) if t.elapsed() > std::time::Duration::from_secs(8) => {
                        let _ = c.kill();
                        return;
                    }
                    Some(_) => {}
                },
                Some(_) => {}
            }
        }
    });
    // The process stays where the stop watcher finds it while its output
    // is read; then it is taken (the watcher ends).
    let mut stdout = child
        .lock()
        .map_err(|e| e.to_string())?
        .as_mut()
        .and_then(|c| c.stdout.take())
        .ok_or("no output")?;
    let mut text = String::new();
    let read = std::io::Read::read_to_string(&mut stdout, &mut text);
    if let Some(mut ch) = child.lock().ok().and_then(|mut g| g.take()) {
        let _ = ch.wait();
    }
    read.map_err(|e| e.to_string())?;
    if text.contains("RS-NO-PERF") {
        return Err(format!(
            "perf is not installed in WSL {distro}. {}",
            wsl::install_hint("perf")
        ));
    }
    let body = text.split_once(MARK).map_or("", |(_, b)| b);
    let map = crate::remote::PathMap::new(distro);
    let mut p = perf::parse_script(body, &|f| map.local(f));
    if p.is_empty() {
        return Err(format!(
            "perf recorded no samples in WSL {distro} (is perf allowed? sudo sysctl kernel.perf_event_paranoid=1).\n{}",
            text.lines().take(5).collect::<Vec<_>>().join("\n")
        ));
    }
    p.program = format!("{exe} (WSL {distro})");
    if p.duration.is_zero() {
        p.duration = started.elapsed();
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_shortened_for_the_flame_graph() {
        assert_eq!(
            short_name("std::collections::hash::map::HashMap<K,V>::insert"),
            "map::HashMap<K,V>::insert"
        );
        assert_eq!(short_name("app::work"), "app::work");
        assert_eq!(short_name("main"), "main");
    }
}
