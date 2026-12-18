//! The integrated terminal: View > Tool Windows > Terminal (Ctrl+`) and
//! the Terminal menu.  Terminals are tabs of the bottom pane's Terminal
//! page, each a shell (PowerShell, Command Prompt, Git Bash, a WSL
//! distribution; `$SHELL` on Linux) started in the project folder with the
//! toolchains the IDE builds with on its `PATH`.  A tab can be split in
//! two; Run > Run in Terminal builds the project and runs it in a terminal
//! of its own; Ctrl+Click on a `file:line` in the output opens the file
//! there.  The shell choice, scrollback and copy-on-select are in Tools >
//! Options > Terminal.

use std::path::PathBuf;

use super::*;
use crate::terminal::{self as term, Shell};
use ccl::extra::TextPos;
use ccl::extra::terminal::{PtyCommand, Terminal, TerminalLinkArgs, TerminalTheme};
use ccl::stdctrls::{CheckBox, Label};

/// The page id.
pub const PAGE: &str = "terminal";

const MENU: &str = "Termi&nal";
const SET_SHELL: &str = "terminal.shell";
const SET_SCROLLBACK: &str = "terminal.scrollback";
const SET_COPY_ON_SELECT: &str = "terminal.copy_on_select";
/// `On shell exit`: `always` closes the tab, `keep` leaves it, anything else
/// (the default) closes it when the shell ended cleanly.
const SET_ON_EXIT: &str = "terminal.on_exit";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("Terminal.Toggle", "&Terminal")
        .menu("&View/Tool &Windows")
        .group(FEATURE_GROUP)
        .key("Ctrl+`"),
    CommandSpec::new("Terminal.New", "&New Terminal")
        .menu(MENU)
        .group(10)
        .key("Shift+Ctrl+`")
        .tool("terminal", "New terminal (Shift+Ctrl+`)"),
    CommandSpec::new("Terminal.NewInRoot", "Terminal: New Terminal in Root..."),
    CommandSpec::new("Terminal.NewWith", "New Terminal &With Shell...")
        .menu(MENU)
        .group(10),
    CommandSpec::new("Terminal.Split", "&Split Terminal")
        .menu(MENU)
        .group(10)
        .key("Shift+Ctrl+5"),
    CommandSpec::new("Terminal.RunSelection", "Run &Selected Text")
        .menu(MENU)
        .group(20)
        .context("Run Selection in &Terminal"),
    CommandSpec::new("Terminal.RunProject", "Run in &Terminal")
        .menu("&Run")
        .group(FEATURE_GROUP),
    CommandSpec::new("Terminal.Clear", "&Clear Terminal")
        .menu(MENU)
        .group(30),
    CommandSpec::new("Terminal.Kill", "&Kill Terminal")
        .menu(MENU)
        .group(30),
    CommandSpec::new("Terminal.Restart", "&Restart Terminal")
        .menu(MENU)
        .group(30),
    CommandSpec::new("Terminal.DefaultShell", "Select Default S&hell...")
        .menu(MENU)
        .group(40),
    CommandSpec::new("Terminal.Next", "Terminal: Focus Next Terminal"),
];

/// Focuses `id` now and once more after the command that made it is
/// done (the IDE may move the focus while it finishes).
pub fn focus_later(app: &mut App, id: ComponentId) {
    app.set_focus(id);
    app.sender().queue(move |app| {
        app.set_focus(id);
    });
}

/// What a terminal runs: an interactive shell, or a task (a program run
/// from Run in Terminal, a run configuration, a code lens, a tool).  A shell
/// that ends is closed according to Options > Terminal > On shell exit; a
/// task is never closed on its own: its output stays to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    Shell,
    Task,
}

/// Tools > Options > Terminal > On shell exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OnShellExit {
    /// Close the tab whatever the exit code.
    Always,
    /// Close the tab when the shell ended cleanly, else keep it with the exit code.
    #[default]
    CleanOnly,
    /// Never close the tab on its own.
    Keep,
}

impl OnShellExit {
    fn from_setting(v: Option<&str>) -> OnShellExit {
        match v {
            Some("always") => OnShellExit::Always,
            Some("keep") => OnShellExit::Keep,
            _ => OnShellExit::CleanOnly,
        }
    }

    fn setting(self) -> &'static str {
        match self {
            OnShellExit::Always => "always",
            OnShellExit::Keep => "keep",
            OnShellExit::CleanOnly => "",
        }
    }

    /// Whether a shell that ended with `code` closes its tab.
    pub fn closes(self, code: i32) -> bool {
        match self {
            OnShellExit::Always => true,
            OnShellExit::CleanOnly => term::is_clean_exit(code),
            OnShellExit::Keep => false,
        }
    }
}

/// How a terminal was started (kept for Restart and for the exit rules).
struct TermInfo {
    cmd: PtyCommand,
    kind: TerminalKind,
}

/// One tab: a terminal, or two side by side.
struct Session {
    sheet: Handle<TabSheet>,
    terms: Vec<Handle<Terminal>>,
    /// The pane last focused.
    active: usize,
    caption: String,
    /// What the tab was opened for (a split pane is a shell).
    kind: TerminalKind,
}

#[derive(Default)]
pub struct TerminalFeature {
    /// The folder the next new terminal starts in (Terminal: New Terminal in Root...), once.
    next_dir: Option<PathBuf>,
    shells: Option<Vec<Shell>>,
    sessions: Vec<Session>,
    pages: Option<Handle<PageControl>>,
    empty: Option<Handle<Panel>>,
    shell_combo: Option<Handle<ComboBox>>,
    popup: Option<ComponentId>,
    /// Run in Terminal is waiting for its build.
    run_pending: bool,
    /// How each terminal was started, by terminal id.
    info: std::collections::HashMap<ComponentId, TermInfo>,
}

impl TerminalFeature {
    /// The shells installed (looked for once).
    /// Until the background look (`setup`) is done, the shells that need no waiting
    /// (TRUST-29: `wsl -l -q` must not run on the UI thread).
    fn shells(&self) -> std::borrow::Cow<'_, [Shell]> {
        match &self.shells {
            Some(s) => std::borrow::Cow::Borrowed(s.as_slice()),
            None => std::borrow::Cow::Owned(term::quick_shells()),
        }
    }

    /// The default shell: the one chosen in Options, else the first found.
    fn default_shell(&self, ide: &Ide) -> Option<Shell> {
        let want = ide.feature_setting(SET_SHELL).map(str::to_string);
        let shells = self.shells();
        want.and_then(|w| shells.iter().find(|s| s.id == w).cloned())
            .or_else(|| shells.first().cloned())
    }

    /// Where terminals start: the project folder, else the active file's.
    fn start_dir(ide: &Ide, app: &App) -> Option<PathBuf> {
        ide.project_root
            .clone()
            .or_else(|| {
                ide.active_path(app)
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            })
            .or_else(crate::lang::home_dir)
    }

    /// `PATH` with the toolchains the IDE uses in front.
    fn toolchain_path(ide: &Ide) -> Option<String> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = crate::designer::toolchain::cargo_bin_dir().filter(|d| d.is_dir()) {
            dirs.push(d);
        }
        for l in crate::lang::all() {
            if let Some(exe) = ide.toolchain_of(*l)
                && let Some(d) = exe.parent()
                && !dirs.iter().any(|x| x == d)
            {
                dirs.push(d.to_path_buf());
            }
        }
        term::path_with(&dirs)
    }

    fn theme(ide: &Ide) -> TerminalTheme {
        if let Some(c) = super::theme::custom() {
            return c.terminal.clone();
        }
        if ide.dark_editors() {
            TerminalTheme::dark()
        } else {
            TerminalTheme::light()
        }
    }

    /// The keys a terminal leaves to the IDE.
    fn pass_keys(ide: &Ide) -> Vec<ShortCut> {
        let mut cmds = vec![
            IdeCommand::CommandPalette,
            IdeCommand::QuickOpen,
            IdeCommand::NextTab,
            IdeCommand::PreviousTab,
            IdeCommand::Run,
            IdeCommand::Compile,
            IdeCommand::ProgramReset,
        ];
        cmds.extend(COMMANDS.iter().map(|c| c.command()));
        cmds.into_iter()
            .map(|c| ide.shortcut_of(c))
            .filter(|k| k.key.is_some())
            .collect()
    }

    // ---- the page ---------------------------------------------------------------------

    fn build_page(&mut self, ide: &mut Ide, app: &mut App, sheet: Handle<TabSheet>) {
        let me = ide.component_id();
        let bar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(30);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let tbar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Term",
            vec![
                tool(
                    "new",
                    "square-terminal",
                    "New Terminal",
                    "Shift+Ctrl+`",
                    "start the shell chosen at the right in a new terminal",
                )
                .cmd("Terminal.New"),
                tool(
                    "split",
                    "columns-2",
                    "Split Terminal",
                    "Shift+Ctrl+5",
                    "show a second terminal beside this one",
                )
                .cmd("Terminal.Split"),
                SEP,
                tool(
                    "clear",
                    "eraser",
                    "Clear Terminal",
                    "",
                    "clear the terminal's screen and scrollback",
                )
                .cmd("Terminal.Clear"),
                tool(
                    "restart",
                    "rotate-ccw",
                    "Restart Terminal",
                    "",
                    "start the program of an ended terminal again",
                )
                .cmd("Terminal.Restart"),
                tool(
                    "kill",
                    "trash-2",
                    "Kill Terminal",
                    "",
                    "end the terminal's program and close it",
                )
                .cmd("Terminal.Kill"),
            ],
        );
        tbar.place(app, Rect::bounds(2, 1, tbar.width, 28));
        let x = 4 + tbar.width;
        let combo = app.create_control::<ComboBox>(Some(me), bar.id());
        app[combo].style = ComboBoxStyle::DropDownList;
        app[combo].ctl.set_bounds(x + 8, 4, 220, 22);
        app[combo]
            .ctl
            .set_hint("The shell new terminals start (Tools > Options > Terminal)");
        app[combo].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                let i = app.get::<ComboBox>(sid).map_or(-1, |c| c.item_index());
                features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                    if let Some(s) = usize::try_from(i)
                        .ok()
                        .and_then(|i| f.shells().get(i).cloned())
                    {
                        ide.set_feature_setting(app, SET_SHELL, s.id);
                    }
                });
            });
        });
        self.shell_combo = Some(combo);
        self.fill_shell_combo(ide, app);

        let pages = app.create_control::<PageControl>(Some(me), sheet.id());
        app[pages].ctl.set_align(Align::Client);
        app[pages].set_show_close_buttons(true);
        app[pages].on_close_tab.set(move |app, _, a| {
            let page = a.page;
            a.allow = false;
            app.defer_until_back(page, move |app| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                    f.close_session_of(ide, app, page, true)
                });
            });
        });
        app[pages].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, _, app| {
                    f.focus_active(app)
                });
            });
        });
        app[pages].ctl.set_visible(false);
        self.pages = Some(pages);

        // No terminal yet: what to do.
        let empty = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[empty];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let label = app.create_control::<Label>(Some(me), empty.id());
        app[label].ctl.set_caption("No terminal is open. Terminal > New Terminal (Shift+Ctrl+`) starts your shell in the project folder, with the Rust, Zig and Nim toolchains on its PATH.");
        app[label].ctl.set_position(12, 14);
        let b = app.create_control::<Button>(Some(me), empty.id());
        app[b].ctl.set_caption("New Terminal");
        app[b].ctl.set_bounds(12, 40, 120, 26);
        app[b].ctl.on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand("Terminal.New")))
            });
        });
        self.empty = Some(empty);

        // The terminals' context menu.
        let popup = app.create::<PopupMenu>(Some(me)).id();
        for (caption, cmd) in [
            ("&Copy\tCtrl+C", "copy"),
            ("&Paste\tCtrl+V", "paste"),
            ("Select &All", "select_all"),
            ("-", ""),
            ("C&lear", "Terminal.Clear"),
            ("&Split Terminal\tShift+Ctrl+5", "Terminal.Split"),
            ("&Restart Terminal", "Terminal.Restart"),
            ("&Kill Terminal", "Terminal.Kill"),
        ] {
            let item = app.create_menu_item(Some(me), popup, caption);
            if cmd.is_empty() {
                continue;
            }
            app[item].on_click.set(move |app, _, _| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                    f.context_command(ide, app, cmd)
                });
            });
        }
        self.popup = Some(popup);
    }

    /// The shell box lists the shells found, the default selected (empty
    /// while they are being looked for).
    fn fill_shell_combo(&self, ide: &Ide, app: &mut App) {
        let (Some(c), Some(shells)) = (self.shell_combo, self.shells.as_ref()) else {
            return;
        };
        let at = ide
            .feature_setting(SET_SHELL)
            .and_then(|w| shells.iter().position(|s| s.id == w))
            .unwrap_or(0);
        app[c]
            .items_mut()
            .set_from_vec(shells.iter().map(|s| s.name.clone()).collect());
        app[c].set_item_index(at as i32);
    }

    fn show_empty_state(&mut self, app: &mut App) {
        let none = self.sessions.is_empty();
        if let Some(p) = self.pages {
            app[p].ctl.set_visible(!none);
        }
        if let Some(e) = self.empty {
            app[e].ctl.set_visible(none);
        }
    }

    // ---- sessions -------------------------------------------------------------------------

    /// Makes a terminal control on `parent` and starts `cmd` in it.
    fn make_terminal(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        parent: ComponentId,
        cmd: &PtyCommand,
        kind: TerminalKind,
    ) -> Option<Handle<Terminal>> {
        let me = ide.component_id();
        let t = app.create_control::<Terminal>(Some(me), parent);
        {
            let o = &ide.settings.editor;
            let tc = &mut app[t];
            tc.ctl.set_align(Align::Client);
            tc.ctl.set_font(Font {
                name: o.font_name.clone(),
                size: o.font_size,
                ..Font::default()
            });
            tc.set_theme(Self::theme(ide));
            tc.set_pass_keys(Self::pass_keys(ide));
            tc.set_scrollback(
                ide.feature_setting(SET_SCROLLBACK)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(10_000),
            );
            tc.copy_on_select = ide.feature_setting(SET_COPY_ON_SELECT) == Some("true");
            tc.ctl.popup_menu = self.popup;
            // An ended shell that stays open takes Enter (restart) or any
            // key (close); a task's output is only read.
            tc.dead_key_events = kind == TerminalKind::Shell;
        }
        self.info.insert(
            t.id(),
            TermInfo {
                cmd: cmd.clone(),
                kind,
            },
        );
        app[t]
            .on_dead_key
            .set(move |app, sender, enter: &mut bool| {
                let (sid, enter) = (sender.base().id(), *enter);
                // Queued, not deferred: the key's character event follows the
                // key and must not reach the editor the focus then goes to.
                app.sender().queue(move |app| {
                    features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                        f.dead_key(ide, app, sid, enter)
                    });
                });
            });
        app[t]
            .on_terminated
            .set(move |app, sender, code: &mut i32| {
                let (sid, code) = (sender.base().id(), *code);
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                        f.terminated(ide, app, sid, code)
                    });
                });
            });
        app[t].on_title_changed.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, _, app| {
                    f.title_changed(app, sid)
                });
            });
        });
        app[t]
            .on_link_click
            .set(move |app, sender, a: &mut TerminalLinkArgs| {
                let (sid, a) = (sender.base().id(), a.clone());
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                        f.open_link(ide, app, sid, &a)
                    });
                });
            });
        app[t].ctl.on_enter.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, _, _| f.note_focus(sid));
            });
        });
        // The pane is laid out before the program starts, so it gets the
        // right size at once.
        app.sync();
        let started = app.with_taken_as::<Terminal, _>(t, |app, tc| tc.start(app, cmd));
        match started {
            Some(Ok(())) => Some(t),
            Some(Err(e)) => {
                let msg = format!("Could not start {}: {e}", cmd.program);
                app[t].feed(format!("\x1b[31m{msg}\x1b[0m\r\n").as_bytes());
                ide.set_status(app, msg);
                Some(t)
            }
            None => None,
        }
    }

    /// Opens a terminal tab running `cmd` (a shell, or a program for a task).
    fn open_session(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        caption: &str,
        cmd: PtyCommand,
        kind: TerminalKind,
    ) {
        let Some(pages) = self.pages else { return };
        let me = ide.component_id();
        ide.show_page(app, PAGE);
        let sheet = app.create_control::<TabSheet>(Some(me), pages.id());
        app[sheet].set_caption(caption);
        self.sessions.push(Session {
            sheet,
            terms: Vec::new(),
            active: 0,
            caption: caption.to_string(),
            kind,
        });
        self.show_empty_state(app);
        app.with_taken_as::<PageControl, _>(pages, |app, pc| pc.select_page(app, Some(sheet.id())));
        if let Some(t) = self.make_terminal(ide, app, sheet.id(), &cmd, kind) {
            if let Some(s) = self.sessions.last_mut() {
                s.terms.push(t);
            }
            focus_later(app, t.id());
        }
    }

    /// A new shell tab.
    fn new_terminal(&mut self, ide: &mut Ide, app: &mut App, shell: Option<Shell>) {
        let Some(shell) = shell.or_else(|| self.default_shell(ide)) else {
            ide.set_status(app, "No shell was found to run in the terminal.");
            return;
        };
        let dir = self.next_dir.take().or_else(|| Self::start_dir(ide, app));
        let path = Self::toolchain_path(ide);
        let cmd = shell.command(dir.as_deref(), path.as_deref());
        let n = self
            .sessions
            .iter()
            .filter(|s| s.kind == TerminalKind::Shell)
            .count()
            + 1;
        let caption = if n == 1 {
            shell.name.clone()
        } else {
            format!("{} ({n})", shell.name)
        };
        self.open_session(ide, app, &caption, cmd, TerminalKind::Shell);
    }

    fn active_session(&self, app: &App) -> Option<usize> {
        let pages = self.pages?;
        let page = app[pages].active_page()?;
        self.sessions.iter().position(|s| s.sheet.id() == page)
    }

    /// The terminal last focused in the active tab.
    fn active_terminal(&self, app: &App) -> Option<Handle<Terminal>> {
        let s = &self.sessions[self.active_session(app)?];
        s.terms.get(s.active).or(s.terms.first()).copied()
    }

    fn focus_active(&mut self, app: &mut App) {
        if let Some(t) = self.active_terminal(app) {
            focus_later(app, t.id());
        }
    }

    fn note_focus(&mut self, t: ComponentId) {
        for s in &mut self.sessions {
            if let Some(i) = s.terms.iter().position(|h| h.id() == t) {
                s.active = i;
            }
        }
    }

    fn session_of(&self, t: ComponentId) -> Option<usize> {
        self.sessions
            .iter()
            .position(|s| s.terms.iter().any(|h| h.id() == t))
    }

    /// Splits the active tab: a second shell beside the first.
    fn split(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(i) = self.active_session(app) else {
            self.new_terminal(ide, app, None);
            return;
        };
        if self.sessions[i].terms.len() >= 2 {
            ide.set_status(
                app,
                "This terminal is split already; New Terminal opens another tab.",
            );
            return;
        }
        let me = ide.component_id();
        let sheet = self.sessions[i].sheet;
        let first = self.sessions[i].terms[0];
        let w = app[sheet].ctl.width();
        app[first].ctl.set_align(Align::Left);
        app[first].ctl.set_width((w / 2).max(120));
        let sp = app.create_control::<Splitter>(Some(me), sheet.id());
        let left = app[first].ctl.width() + 1;
        app[sp].set_align(Align::Left);
        app[sp].set_left(left);
        let Some(shell) = self.default_shell(ide) else {
            return;
        };
        let cmd = shell.command(
            Self::start_dir(ide, app).as_deref(),
            Self::toolchain_path(ide).as_deref(),
        );
        if let Some(t) = self.make_terminal(ide, app, sheet.id(), &cmd, TerminalKind::Shell) {
            self.sessions[i].terms.push(t);
            self.sessions[i].active = 1;
            focus_later(app, t.id());
        }
    }

    /// Closes the tab of `page` (its programs end): the one way a tab goes,
    /// whether the user closed it, killed it or its shell ended.  Closing
    /// the last tab hides the Terminal page, so the bottom pane keeps its
    /// other tabs (and closes with its last one), and the focus goes back
    /// to the editor when the terminal had it.  `user`: the user asked, so
    /// the focus is put somewhere either way.
    fn close_session_of(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId, user: bool) {
        self.remove_session(ide, app, page, user, true);
    }

    /// `close_session_of`; `collapse` false keeps the page showing (a task
    /// tab replaced by a new one at once, with no flicker between).
    fn remove_session(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        page: ComponentId,
        user: bool,
        collapse: bool,
    ) {
        let Some(i) = self.sessions.iter().position(|s| s.sheet.id() == page) else {
            return;
        };
        let s = self.sessions.remove(i);
        let had_focus = s.terms.iter().any(|t| app[*t].ctl.focused());
        for t in &s.terms {
            self.info.remove(&t.id());
            app[*t].kill();
        }
        app.destroy(s.sheet.id());
        self.show_empty_state(app);
        if self.sessions.is_empty() {
            if collapse {
                ide.hide_page(app, PAGE);
                if (had_focus || user)
                    && let Some(e) = ide.active_editor(app)
                {
                    app.set_focus(e.id());
                }
            }
        } else if had_focus || user {
            self.focus_active(app);
        }
        ide.set_status(app, format!("Closed terminal {}.", s.caption));
    }

    /// Closes the terminal `t`: its pane when the tab is split, else the tab.
    fn close_terminal(&mut self, ide: &mut Ide, app: &mut App, t: ComponentId, user: bool) {
        let Some(i) = self.session_of(t) else { return };
        let split = self.sessions[i].terms.len() > 1;
        if split {
            self.info.remove(&t);
        }
        let s = &mut self.sessions[i];
        // A split tab loses the pane; otherwise the tab closes.
        if split {
            let was_focused = app[Handle::<Terminal>::from_id(t)].ctl.focused();
            let at = s.terms.iter().position(|h| h.id() == t).unwrap_or(0);
            let h = s.terms.remove(at);
            app[h].kill();
            app.destroy(t);
            for c in app[s.sheet].ctl.children().to_vec() {
                if app.get::<Splitter>(c).is_some() {
                    app.destroy(c);
                }
            }
            s.active = 0;
            let rest = s.terms[0];
            app[rest].ctl.set_align(Align::Client);
            if was_focused || user {
                focus_later(app, rest.id());
            }
            return;
        }
        let page = s.sheet.id();
        self.close_session_of(ide, app, page, user);
    }

    fn kill_active(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(i) = self.active_session(app) else {
            ide.set_status(app, "No terminal is open.");
            return;
        };
        let s = &self.sessions[i];
        let Some(t) = s
            .terms
            .get(s.active.min(s.terms.len().saturating_sub(1)))
            .copied()
        else {
            return;
        };
        self.close_terminal(ide, app, t.id(), true);
    }

    /// The program of terminal `t` ended with `code`.
    fn terminated(&mut self, ide: &mut Ide, app: &mut App, t: ComponentId, code: i32) {
        let Some(i) = self.session_of(t) else { return };
        let kind = self.info.get(&t).map_or(self.sessions[i].kind, |x| x.kind);
        match kind {
            TerminalKind::Task => {
                // Not an interactive shell: the output stays to be read.
                if let Some(tc) = app.get_mut::<Terminal>(t) {
                    let color = if code == 0 { 32 } else { 31 };
                    tc.feed(
                        format!(
                            "\r\n\x1b[{color}m[Process finished with exit code {code}]\x1b[0m\r\n"
                        )
                        .as_bytes(),
                    );
                }
                let caption = format!("{} (ended)", self.sessions[i].caption);
                app[self.sessions[i].sheet].set_caption(caption);
                ide.set_status(app, format!("Process finished with exit code {code}."));
            }
            TerminalKind::Shell => {
                if self.on_shell_exit(ide).closes(code) {
                    self.close_terminal(ide, app, t, false);
                    return;
                }
                if let Some(tc) = app.get_mut::<Terminal>(t) {
                    let color = if term::is_clean_exit(code) { 32 } else { 31 };
                    let what = match term::signal_of(code) {
                        Some(n) => format!("was terminated by signal {n} (code {code})"),
                        None => format!("exited with code {code}"),
                    };
                    tc.feed(format!("\r\n\x1b[{color}mThe terminal process {what}.\r\nPress Enter to restart, or any other key to close.\x1b[0m\r\n").as_bytes());
                }
                let caption = format!("{} (exited)", self.sessions[i].caption);
                app[self.sessions[i].sheet].set_caption(caption);
                ide.set_status(app, format!("The terminal process exited with code {code}. Terminal > Restart Terminal starts it again."));
            }
        }
    }

    fn on_shell_exit(&self, ide: &Ide) -> OnShellExit {
        OnShellExit::from_setting(ide.feature_setting(SET_ON_EXIT))
    }

    /// A key on an ended shell that stayed open: Enter restarts it, any
    /// other key closes it.
    fn dead_key(&mut self, ide: &mut Ide, app: &mut App, t: ComponentId, enter: bool) {
        if enter {
            self.restart_terminal(ide, app, t);
        } else {
            self.close_terminal(ide, app, t, true);
        }
    }

    /// Starts the program of the ended terminal `t` again, in the same pane.
    fn restart_terminal(&mut self, ide: &mut Ide, app: &mut App, t: ComponentId) {
        let Some(i) = self.session_of(t) else { return };
        if app.get::<Terminal>(t).is_none_or(|tc| tc.is_running()) {
            ide.set_status(app, "The terminal's program is still running.");
            return;
        }
        let Some(cmd) = self.info.get(&t).map(|x| x.cmd.clone()) else {
            return;
        };
        let caption = self.sessions[i].caption.clone();
        app[self.sessions[i].sheet].set_caption(caption);
        app[Handle::<Terminal>::from_id(t)].clear();
        let started = app.with_taken_as::<Terminal, _>(t, |app, tc| tc.start(app, &cmd));
        match started {
            Some(Ok(())) => focus_later(app, t),
            Some(Err(e)) => ide.set_status(app, format!("Could not start {}: {e}", cmd.program)),
            None => {}
        }
    }

    fn title_changed(&mut self, app: &mut App, t: ComponentId) {
        let Some(i) = self.session_of(t) else { return };
        let title = app
            .get::<Terminal>(t)
            .map(|tc| tc.title().trim().to_string())
            .unwrap_or_default();
        if title.is_empty()
            || self.sessions[i].kind == TerminalKind::Task
            || app
                .get::<Terminal>(t)
                .is_none_or(|tc| tc.exit_code().is_some())
        {
            return;
        }
        // Shells put the program or folder in the title: keep it short.
        let short: String = title
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&title)
            .chars()
            .take(32)
            .collect();
        app[self.sessions[i].sheet].set_caption(short);
    }

    fn open_link(&mut self, ide: &mut Ide, app: &mut App, t: ComponentId, a: &TerminalLinkArgs) {
        if a.link.url {
            ccl::utils::open_url(&a.link.target);
            return;
        }
        let start = self.session_of(t).and_then(|_| Self::start_dir(ide, app));
        match term::resolve_link(
            &a.link.target,
            a.cwd.as_deref(),
            start.as_deref(),
            ide.project_root.as_deref(),
        ) {
            Some(path) => {
                let at = (a.link.line > 0).then(|| {
                    TextPos::new(
                        a.link.line as usize - 1,
                        a.link.col.saturating_sub(1) as usize,
                    )
                });
                ide.open_file(app, &path, at);
            }
            None => ide.set_status(app, format!("{} was not found.", a.link.target)),
        }
    }

    fn context_command(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let Some(t) = self.active_terminal(app) else {
            return;
        };
        match cmd {
            "copy" => {
                app.with_taken_as::<Terminal, _>(t, |app, tc| tc.copy(app));
            }
            "paste" => {
                app.with_taken_as::<Terminal, _>(t, |app, tc| tc.paste(app));
            }
            "select_all" => app[t].select_all(),
            other => ide.execute(
                app,
                IdeCommand::Ext(ExtCommand(
                    COMMANDS
                        .iter()
                        .find(|c| c.id == other)
                        .map_or("Terminal.Clear", |c| c.id),
                )),
            ),
        }
    }

    /// The selection of the active editor (or its line) typed into the
    /// terminal.
    fn run_selection(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(e) = ide.active_editor(app) else {
            ide.set_status(
                app,
                "Run Selected Text sends the editor's selection (or its line) to the terminal.",
            );
            return;
        };
        let text = if app[e].has_selection() {
            app[e].selected_text()
        } else {
            app[e].line_text(app[e].caret().line)
        };
        if self.active_terminal(app).is_none() {
            self.new_terminal(ide, app, None);
        }
        let Some(t) = self.active_terminal(app) else {
            return;
        };
        ide.show_page(app, PAGE);
        let text = text.trim_end().to_string() + "\n";
        app[t].send_text(&text);
    }

    /// Run > Run in Terminal: the build first (with everything Compile
    /// does), then the program in a terminal of its own.
    fn run_project(&mut self, ide: &mut Ide, app: &mut App) {
        // TRUST-28: the flag is set only when this command's build really started (a build
        // already running, a refusal or a canceled save start none), so a later build of any
        // kind does not launch the program unasked.
        let was_building = ide.building;
        ide.execute(app, IdeCommand::Compile);
        self.run_pending = !was_building && ide.building;
    }

    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        if !std::mem::take(&mut self.run_pending) || !success {
            return;
        }
        let Some(dir) = ide.build_dir.clone() else {
            return;
        };
        let language = crate::lang::of_project(&dir).unwrap_or_else(crate::lang::rust);
        let line = term::run_command_line(
            language.id(),
            &language.build_command_line(&ide.build_profile()),
            &ide.settings.run_parameters,
        );
        let mut args = split_args(&line);
        if args.is_empty() {
            return;
        }
        let tool = args.remove(0);
        let program = ide
            .toolchain_of(language)
            .map_or(tool, |p| p.to_string_lossy().to_string());
        let mut cmd = PtyCommand::new(program).args(args).cwd(&dir);
        if let Some(p) = Self::toolchain_path(ide) {
            cmd = cmd.env("PATH", p);
        }
        let name = crate::designer::codegen::package_name(&dir);
        // A finished run's tab is replaced.
        self.drop_finished_task(ide, app);
        self.open_session(ide, app, &format!("Run: {name}"), cmd, TerminalKind::Task);
        ide.set_status(app, format!("Running {name} in the terminal ({line})."));
    }

    /// Closes a finished task's tab (a new one replaces it at once, so the
    /// page stays showing).
    fn drop_finished_task(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(i) = self.sessions.iter().position(|s| {
            s.kind == TerminalKind::Task && !s.terms.iter().any(|t| app[*t].is_running())
        }) {
            let page = self.sessions[i].sheet.id();
            self.remove_session(ide, app, page, false, false);
        }
    }

    /// Runs `cargo args` in a terminal of its own (code lens Run).
    pub(super) fn run_cargo(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        label: &str,
        args: Vec<String>,
        dir: Option<PathBuf>,
    ) {
        let dir = dir.or_else(|| ide.project_root.clone());
        if let Some(d) = &dir
            && !ide.require_trust_for(app, d, "Running a program in the terminal")
        {
            return;
        }
        let cargo = crate::designer::toolchain::cargo_command();
        let mut cmd = PtyCommand::new(cargo.to_string_lossy().to_string()).args(args);
        if let Some(d) = dir {
            cmd = cmd.cwd(d);
        }
        if let Some(p) = Self::toolchain_path(ide) {
            cmd = cmd.env("PATH", p);
        }
        self.drop_finished_task(ide, app);
        self.open_session(ide, app, &format!("Run: {label}"), cmd, TerminalKind::Task);
    }

    /// Runs `program args` in a terminal tab of its own, in `cwd` with
    /// `env` added (a run configuration that runs in the terminal).
    pub fn run_program(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        label: &str,
        program: &std::path::Path,
        args: Vec<String>,
        (cwd, env): (&std::path::Path, &[(String, String)]),
    ) {
        // Anything run here may be project code (TRUST-05); the system installer and a remote
        // shell use [`run_program_trusted`](Self::run_program_trusted).
        if !ide.require_trust_for(app, cwd, "Running a program in the terminal") {
            return;
        }
        self.run_program_trusted(ide, app, label, program, args, (cwd, env));
    }

    /// [`run_program`](Self::run_program) without the trust check: for what is not the project's
    /// own code (the dependency installer, a remote shell).
    pub fn run_program_trusted(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        label: &str,
        program: &std::path::Path,
        args: Vec<String>,
        (cwd, env): (&std::path::Path, &[(String, String)]),
    ) {
        let mut cmd = PtyCommand::new(program.to_string_lossy().to_string())
            .args(args)
            .cwd(cwd);
        if let Some(p) = Self::toolchain_path(ide) {
            cmd = cmd.env("PATH", p);
        }
        for (k, v) in env {
            cmd = cmd.env(k.as_str(), v.as_str());
        }
        self.drop_finished_task(ide, app);
        self.open_session(ide, app, &format!("Run: {label}"), cmd, TerminalKind::Task);
    }

    fn select_default_shell(&mut self, ide: &mut Ide, app: &mut App, start: bool) {
        let shells: Vec<Shell> = self.shells().to_vec();
        if shells.is_empty() {
            ide.set_status(app, "No shell was found.");
            return;
        }
        let names: Vec<String> = shells
            .iter()
            .map(|s| format!("{}    {}", s.name, s.program.display()))
            .collect();
        let title = if start {
            "New Terminal With Shell"
        } else {
            "Select Default Shell"
        };
        let Some(i) =
            crate::designer::ide::code::quick_pick_dialog(app, title, "Shell", names, false)
        else {
            return;
        };
        let shell = shells[i].clone();
        if start {
            self.new_terminal(ide, app, Some(shell));
        } else {
            ide.set_feature_setting(app, SET_SHELL, shell.id.clone());
            if let Some(c) = self.shell_combo {
                app[c].set_item_index(i as i32);
            }
            ide.set_status(app, format!("New terminals start {}.", shell.name));
        }
    }

    /// Options or the theme changed: every terminal follows.
    fn apply_settings(&mut self, ide: &mut Ide, app: &mut App) {
        let theme = Self::theme(ide);
        let keys = Self::pass_keys(ide);
        let font = Font {
            name: ide.settings.editor.font_name.clone(),
            size: ide.settings.editor.font_size,
            ..Font::default()
        };
        let copy = ide.feature_setting(SET_COPY_ON_SELECT) == Some("true");
        for s in &self.sessions {
            for t in &s.terms {
                let tc = &mut app[*t];
                tc.set_theme(theme.clone());
                tc.set_pass_keys(keys.clone());
                tc.ctl.set_font(font.clone());
                tc.copy_on_select = copy;
            }
        }
        self.fill_shell_combo(ide, app);
        // The policy applies live to shells that ended and stayed open.
        let policy = self.on_shell_exit(ide);
        let ended: Vec<ComponentId> = self
            .sessions
            .iter()
            .flat_map(|s| s.terms.iter())
            .filter(|t| {
                self.info
                    .get(&t.id())
                    .is_some_and(|x| x.kind == TerminalKind::Shell)
            })
            .filter(|t| app[**t].exit_code().is_some_and(|c| policy.closes(c)))
            .map(|t| t.id())
            .collect();
        for t in ended {
            self.close_terminal(ide, app, t, false);
        }
    }

    /// The terminals open (for tests and tools).
    pub fn terminals(&self) -> Vec<Handle<Terminal>> {
        self.sessions
            .iter()
            .flat_map(|s| s.terms.iter().copied())
            .collect()
    }
}

impl IdeFeature for TerminalFeature {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Terminal",
            place: PagePlace::Bottom,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        // Not `detect_shells`: the dialog does not wait for `wsl -l`.
        vec![Box::new(TerminalOptions {
            shells: self.shells.clone().unwrap_or_else(term::quick_shells),
            ..Default::default()
        })]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(sheet) = ide.page(PAGE) {
            self.build_page(ide, app, sheet);
            self.show_empty_state(app);
        }
        // Finding the shells runs `wsl -l -q` (slow when WSL is cold): off
        // the UI thread, so startup does not wait for it.
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let shells = term::detect_shells();
            sender.queue(move |app| {
                features::with_feature::<TerminalFeature, _>(app, me, |f, ide, app| {
                    f.shells.get_or_insert(shells);
                    f.fill_shell_combo(ide, app);
                });
            });
        });
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            "Terminal.Toggle" => {
                let focused = self
                    .active_terminal(app)
                    .is_some_and(|t| app[t].ctl.focused());
                if focused {
                    // Back to the editor.
                    if let Some(e) = ide.active_editor(app) {
                        app.set_focus(e.id());
                    }
                } else if self.sessions.is_empty() {
                    self.new_terminal(ide, app, None);
                } else {
                    ide.show_page(app, PAGE);
                    self.focus_active(app);
                }
            }
            "Terminal.New" => self.new_terminal(ide, app, None),
            "Terminal.NewInRoot" => {
                // A terminal in a root of the workspace chosen by name (the active root's is Terminal.New).
                let roots: Vec<(String, PathBuf)> = ide
                    .roots()
                    .iter()
                    .filter(|r| !r.is_missing())
                    .map(|r| (r.display_name(), r.path.clone()))
                    .collect();
                if roots.len() < 2 {
                    return self.new_terminal(ide, app, None);
                }
                let names: Vec<String> = roots
                    .iter()
                    .map(|(n, p)| format!("{n}  ({})", p.display()))
                    .collect();
                if let Some(i) =
                    quick_pick_dialog(app, "New Terminal in Root", "Choose the root", names, false)
                {
                    self.next_dir = Some(roots[i].1.clone());
                    self.new_terminal(ide, app, None);
                }
            }
            "Terminal.NewWith" => self.select_default_shell(ide, app, true),
            "Terminal.DefaultShell" => self.select_default_shell(ide, app, false),
            "Terminal.Split" => self.split(ide, app),
            "Terminal.Kill" => self.kill_active(ide, app),
            "Terminal.Restart" => {
                if let Some(t) = self.active_terminal(app) {
                    self.restart_terminal(ide, app, t.id());
                } else {
                    ide.set_status(app, "No terminal is open.");
                }
            }
            "Terminal.Clear" => {
                if let Some(t) = self.active_terminal(app) {
                    app[t].clear();
                }
            }
            "Terminal.RunSelection" => self.run_selection(ide, app),
            "Terminal.RunProject" => self.run_project(ide, app),
            "Terminal.Next" => {
                if let Some(pages) = self.pages {
                    app.with_taken_as::<PageControl, _>(pages, |app, pc| {
                        pc.select_next_page(app, true)
                    });
                    self.focus_active(app);
                }
            }
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::BuildFinished { success } => self.build_finished(ide, app, *success),
            IdeEvent::ProjectClosed(_) => self.run_pending = false,
            IdeEvent::SettingsChanged => self.apply_settings(ide, app),
            IdeEvent::Shutdown => {
                for s in &self.sessions {
                    for t in &s.terms {
                        app[*t].kill();
                    }
                }
            }
            _ => {}
        }
    }
}

/// Tools > Options > Terminal.
#[derive(Default)]
struct TerminalOptions {
    shells: Vec<Shell>,
    shell: Option<Handle<ComboBox>>,
    scrollback: Option<Handle<Edit>>,
    copy: Option<Handle<CheckBox>>,
    on_exit: Option<Handle<ComboBox>>,
}

impl OptionsPage for TerminalOptions {
    fn caption(&self) -> &str {
        "Terminal"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Terminal");
        // The shell chosen stays chosen when it is not listed (WSL not
        // asked yet).
        if let Some(id) = values
            .get(SET_SHELL)
            .filter(|id| !id.is_empty() && !self.shells.iter().any(|s| s.id == *id))
        {
            let name = id
                .strip_prefix("wsl:")
                .map_or_else(|| id.to_string(), |d| format!("WSL: {d}"));
            self.shells.push(Shell {
                id: id.to_string(),
                name,
                program: PathBuf::new(),
                args: Vec::new(),
            });
        }
        let at = values
            .get(SET_SHELL)
            .and_then(|id| self.shells.iter().position(|s| s.id == id))
            .unwrap_or(0);
        self.shell = Some(page.combo(
            app,
            "Shell for new terminals:",
            self.shells.iter().map(|s| s.name.clone()).collect(),
            at as i32,
            Width::Fixed(300),
        ));
        self.scrollback = Some(page.edit(
            app,
            "Scrollback (lines):",
            values.get(SET_SCROLLBACK).unwrap_or("10000"),
            Width::Fixed(100),
        ));
        let at = match OnShellExit::from_setting(values.get(SET_ON_EXIT)) {
            OnShellExit::Always => 0,
            OnShellExit::CleanOnly => 1,
            OnShellExit::Keep => 2,
        };
        self.on_exit = Some(page.combo(
            app,
            "On shell exit:",
            vec![
                "Close always".into(),
                "Close if exit code is 0".into(),
                "Keep open".into(),
            ],
            at,
            Width::Fixed(300),
        ));
        self.copy = Some(page.check(
            app,
            "Copy the selection when the mouse button is released",
            values.get_bool(SET_COPY_ON_SELECT, false),
        ));
        page.text(
            app,
            "Terminals start in the project folder with the toolchains the IDE builds with on their PATH. Ctrl+Click a file:line in the output to open it; Ctrl+C copies a selection, otherwise it interrupts.",
        );
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.shell
            && let Some(s) = usize::try_from(app[c].item_index())
                .ok()
                .and_then(|i| self.shells.get(i))
        {
            values.set(SET_SHELL, s.id.clone());
        }
        if let Some(e) = self.scrollback {
            let v = app[e]
                .text()
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n != 10_000)
                .map(|n| n.min(1_000_000).to_string())
                .unwrap_or_default();
            values.set(SET_SCROLLBACK, v);
        }
        if let Some(c) = self.on_exit {
            let v = match app[c].item_index() {
                0 => OnShellExit::Always,
                2 => OnShellExit::Keep,
                _ => OnShellExit::CleanOnly,
            };
            values.set(SET_ON_EXIT, v.setting());
        }
        if let Some(k) = self.copy {
            values.set(
                SET_COPY_ON_SELECT,
                if app[k].checked() { "true" } else { "" },
            );
        }
    }
}
