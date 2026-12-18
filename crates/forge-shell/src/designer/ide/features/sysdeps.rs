//! Install missing tools, and the system check (Tools > Check
//! Dependencies, Help > Check System).
//!
//! One service for every place that used to print an `apt` command: the
//! C++ toolchain dialog, Nim's C compiler, Python's venv, the first-run
//! check.  [`Ide::install_missing_tools`] computes what is missing by
//! looking ([`crate::sysdeps::detect`]), shows the exact commands and sizes,
//! and offers the administrator install (polkit's prompt, else `sudo` in
//! the Terminal pane: the IDE never sees a password), the install in the
//! home folder, and the command to copy.  Nothing runs without a click on
//! the button that names it.

use super::*;
use crate::sysdeps::{self, Context, Dep, PackageManager, Privilege, deps, detect, plan as sdplan};
use ccl::forms::Form;
use ccl::stdctrls::{Button, Label, Memo, ScrollStyle};
use ccl::types::{ModalResult, Position};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Tools > Check Dependencies.
pub const CHECK: &str = "Sysdeps.Check";
/// Tools > Install Missing Tools.
pub const INSTALL: &str = "Sysdeps.Install";
/// Help > Check System.
pub const CHECK_HELP: &str = "Sysdeps.CheckHelp";
/// The method last chosen (`admin` or `home`).
const METHOD: &str = "sysdeps.method";

#[derive(Default)]
pub struct SysdepsFeature;

impl IdeFeature for SysdepsFeature {
    fn id(&self) -> &'static str {
        "sysdeps"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        if !cfg!(unix) {
            return Vec::new();
        }
        vec![
            CommandSpec::new(CHECK, "Check &Dependencies...")
                .menu("&Tools")
                .group(44),
            CommandSpec::new(INSTALL, "Install &Missing Tools...")
                .menu("&Tools")
                .group(44),
            CommandSpec::new(CHECK_HELP, "Check &System...")
                .menu("&Help")
                .group(30),
        ]
    }
    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == CHECK || cmd == CHECK_HELP {
            ide.system_check_dialog(app);
        } else if cmd == INSTALL {
            // What the IDE needs first; when that is all there, whatever else is missing.
            let probe = detect::CurrentProbe;
            let all: Vec<Dep> = detect::missing(deps::ALL, &probe);
            let required: Vec<Dep> = all
                .iter()
                .copied()
                .filter(|d| !deps::info_of(*d).optional)
                .collect();
            let wanted = if required.is_empty() { all } else { required };
            ide.install_missing_tools(app, &wanted, "");
        }
    }
}

/// What the install dialog ended with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Close,
    /// Install in the home folder.
    Home,
    /// Run this `sudo` command in the Terminal pane.
    Terminal(Vec<String>),
}

pub fn caption_of(d: Dep) -> &'static str {
    deps::info_of(d).name
}

impl Ide {
    /// Asks to install what of `wanted` is missing, with the dialog described
    /// in the module.  Returns whether nothing is missing now.
    pub fn install_missing_tools(&mut self, app: &mut App, wanted: &[Dep], intro: &str) -> bool {
        let missing = detect::missing(wanted, &detect::CurrentProbe);
        if missing.is_empty() {
            self.set_status(app, "Nothing is missing.");
            return true;
        }
        let ctx = Context::detect();
        let refresh = ctx.distro.usable_manager() == Some(PackageManager::Apt)
            && sdplan::apt_lists_stale(
                std::path::Path::new("/var/lib/apt/lists"),
                std::time::SystemTime::now(),
            );
        let plan = ctx.plan(&missing, &|pm, n| sdplan::package_exists(pm, n), refresh);
        let names = missing
            .iter()
            .map(|d| caption_of(*d))
            .collect::<Vec<_>>()
            .join(", ");
        self.add_message(
            app,
            format!("Missing: {names}. Tools > Check Dependencies installs them."),
            None,
        );
        let remembered = self.feature_setting(METHOD).map(str::to_string);
        let (choice, log) = install_dialog(app, intro, &ctx, &plan, remembered.as_deref());
        for l in log {
            self.add_output(app, l);
        }
        match choice {
            Choice::Close => {}
            Choice::Home => {
                self.set_feature_setting(app, METHOD, "home");
                let keys: Vec<&str> = plan.userspace.iter().map(|(_, k)| *k).collect();
                let then: super::setup::Then = Box::new(|ide, app, ok| {
                    ide.set_status(
                        app,
                        if ok {
                            "Installed in your home folder."
                        } else {
                            "The installation did not finish: see Messages (Retry is there)."
                        },
                    )
                });
                self.install_recipes(app, &keys, intro, Some(then));
            }
            Choice::Terminal(argv) => {
                self.set_feature_setting(app, METHOD, "admin");
                let prog =
                    crate::lang::find_on_path(&argv[0]).unwrap_or_else(|| argv[0].clone().into());
                let dir = crate::lang::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"));
                let args = argv[1..].to_vec();
                self.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program_trusted(ide, app, "Install tools", &prog, args, (&dir, &[]))
                });
                self.set_status(app, "Type your password in the Terminal pane; when it ends, Tools > Check Dependencies looks again.");
            }
        }
        detect::missing(wanted, &detect::CurrentProbe).is_empty()
    }

    /// Tools > Check Dependencies / Help > Check System.
    pub fn system_check_dialog(&mut self, app: &mut App) {
        loop {
            let ctx = Context::detect();
            let rows: Vec<(Dep, bool)> = deps::ALL
                .iter()
                .map(|d| (*d, detect::present(*d, &detect::CurrentProbe)))
                .collect();
            let (required, all): (Vec<Dep>, Vec<Dep>) = {
                let miss: Vec<Dep> = rows.iter().filter(|(_, ok)| !ok).map(|(d, _)| *d).collect();
                (
                    miss.iter()
                        .copied()
                        .filter(|d| !deps::info_of(*d).optional)
                        .collect(),
                    miss,
                )
            };
            let report = check_report(&ctx, &rows);
            let w = 760;
            let h = 600;
            let form = app.create_form::<Form>();
            {
                let f = &mut app[form];
                f.set_caption("Check System");
                f.set_size(w, h);
                f.set_position(Position::MainFormCenter);
            }
            let fid = form.id();
            let memo = app.create_control::<Memo>(Some(fid), fid);
            {
                let m = &mut app[memo];
                m.ctl.set_bounds(12, 12, w - 24, h - 90);
                m.set_read_only(true);
                m.set_scroll_bars(ScrollStyle::Vertical);
                m.set_text(&report);
            }
            let mut x = 12;
            let buttons: Vec<(String, ModalResult, bool)> = vec![
                (
                    "Install missing required".into(),
                    ModalResult::Yes,
                    !required.is_empty(),
                ),
                (
                    "Install all missing".into(),
                    ModalResult::All,
                    !all.is_empty(),
                ),
                ("Check again".into(), ModalResult::Retry, true),
                ("Copy report".into(), ModalResult::No, true),
                ("Close".into(), ModalResult::Cancel, true),
            ];
            for (caption, result, enabled) in &buttons {
                let b = app.create_control::<Button>(Some(fid), fid);
                app[b].set_caption(caption);
                app[b].set_modal_result(*result);
                app[b].ctl.set_enabled(*enabled);
                app[b].set_cancel(*result == ModalResult::Cancel);
                let bw = (caption.chars().count() as i32 * 8 + 24).max(90);
                app[b].set_bounds(x, h - 60, bw, 28);
                x += bw + 8;
            }
            app.sync();
            let r = app.show_modal(fid);
            app.destroy(form);
            match r {
                ModalResult::Yes => {
                    self.install_missing_tools(
                        app,
                        &required,
                        "The System Check found tools the IDE needs.",
                    );
                }
                ModalResult::All => {
                    self.install_missing_tools(
                        app,
                        &all,
                        "The System Check found tools that are not installed.",
                    );
                }
                ModalResult::No => {
                    app.set_clipboard_text(&report);
                    self.set_status(app, "The report is on the clipboard.");
                    continue;
                }
                ModalResult::Retry => continue,
                _ => {}
            }
            return;
        }
    }
}

/// The text of the System Check.
pub fn check_report(ctx: &Context, rows: &[(Dep, bool)]) -> String {
    let mut s = format!(
        "{}\nPrivilege for installs: {}\n",
        ctx.summary(),
        match ctx.privilege {
            Privilege::Root => "you are root",
            Privilege::Pkexec => "pkexec (a graphical password prompt)",
            Privilege::Sudo => "sudo (in the Terminal pane)",
            Privilege::Unavailable => "none (no pkexec or sudo)",
        }
    );
    if let Some(m) = ctx.distro.immutable_message() {
        s.push_str(&format!("\n{m}\n"));
    }
    s.push('\n');
    for (d, ok) in rows {
        let i = deps::info_of(*d);
        let mark = if *ok {
            "\u{2714}"
        } else if i.optional {
            "-"
        } else {
            "\u{2716}"
        };
        s.push_str(&format!(
            "{mark}  {}{}: {}\n",
            i.name,
            if *ok || !i.optional {
                ""
            } else {
                " (optional)"
            },
            i.purpose
        ));
    }
    let bad = rows
        .iter()
        .filter(|(d, ok)| !ok && !deps::info_of(*d).optional)
        .count();
    s.push_str(&if bad == 0 {
        "\nEverything the IDE needs is there.\n".to_string()
    } else {
        format!(
            "\n{bad} required tool{} missing.\n",
            if bad == 1 { " is" } else { "s are" }
        )
    });
    s
}

/// The install dialog.  Returns what to do next and the lines to put in the Output pane.
pub fn install_dialog(
    app: &mut App,
    intro: &str,
    ctx: &Context,
    plan: &sysdeps::InstallPlan,
    remembered: Option<&str>,
) -> (Choice, Vec<String>) {
    let (w, h) = (760, 560);
    let form = app.create_form::<Form>();
    {
        let f = &mut app[form];
        f.set_caption("Install missing tools");
        f.set_size(w, h);
        f.set_position(Position::MainFormCenter);
    }
    let fid = form.id();
    let head = app.create_control::<Label>(Some(fid), fid);
    app[head].set_caption(if intro.is_empty() {
        ctx.summary()
    } else {
        format!("{intro}\n{}", ctx.summary())
    });
    app[head].set_word_wrap(true);
    app[head].set_bounds(12, 8, w - 24, 56);
    let memo = app.create_control::<Memo>(Some(fid), fid);
    {
        let m = &mut app[memo];
        m.ctl.set_bounds(12, 68, w - 24, h - 158);
        m.set_read_only(true);
        m.set_scroll_bars(ScrollStyle::Vertical);
        m.set_text(&plan.describe());
    }
    let status = app.create_control::<Label>(Some(fid), fid);
    app[status].set_caption("");
    app[status].set_bounds(12, h - 84, w - 24, 20);

    let choice: Rc<RefCell<Choice>> = Rc::new(RefCell::new(Choice::Close));
    let cancel = Arc::new(AtomicBool::new(false));
    // Workers answer after the dialog closed too, when their ids belong to another form.
    let open = Arc::new(AtomicBool::new(true));
    let running = Rc::new(Cell::new(false));
    let can_admin = plan.system.is_some()
        && plan
            .system
            .as_ref()
            .is_some_and(|c| c.privilege != Privilege::Unavailable);
    let can_home = !plan.userspace.is_empty();
    let prefer_home = remembered == Some("home") && can_home || (!can_admin && can_home);

    let mut x = 12;
    let mk = |app: &mut App,
              caption: &str,
              enabled: bool,
              default: bool,
              x: &mut i32|
     -> Handle<Button> {
        let b = app.create_control::<Button>(Some(fid), fid);
        app[b].set_caption(caption);
        app[b].ctl.set_enabled(enabled);
        app[b].set_default(default);
        let bw = (caption.chars().count() as i32 * 8 + 24).max(90);
        app[b].set_bounds(*x, h - 52, bw, 28);
        *x += bw + 8;
        b
    };
    let admin = mk(
        app,
        "Install (administrator)",
        can_admin,
        can_admin && !prefer_home,
        &mut x,
    );
    let home = mk(
        app,
        "Install in my home folder",
        can_home,
        prefer_home,
        &mut x,
    );
    let copy = mk(
        app,
        "Copy the command",
        plan.system.is_some(),
        false,
        &mut x,
    );
    let close = mk(app, "Close", true, false, &mut x);
    app[close].set_cancel(true);

    // The sizes: a dry run on a worker, added to the text when it is done.
    if let (Some(pm), Some(cmd)) = (plan.manager, plan.system.as_ref()) {
        let packages = plan.resolved.packages.clone();
        let sender = app.sender();
        let _ = cmd;
        let open = open.clone();
        std::thread::spawn(move || {
            let argv = sdplan::dry_run_command(pm, &packages);
            let out = std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .stdin(std::process::Stdio::null())
                .output();
            let text = match out {
                Ok(o) if o.status.success() || pm == PackageManager::Dnf => {
                    let t = String::from_utf8_lossy(&o.stdout).to_string()
                        + &String::from_utf8_lossy(&o.stderr);
                    let d = sdplan::parse_dry_run(pm, &t);
                    if d == sdplan::DryRun::default() {
                        String::new()
                    } else {
                        format!("Size: {}", d.summary())
                    }
                }
                _ => String::new(),
            };
            if !text.is_empty() {
                sender.queue(move |app| {
                    if !open.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Some(m) = app.get_mut::<Memo>(memo.id()) {
                        m.append("");
                        m.append(text);
                    }
                });
            }
        });
    }

    if let Some(c) = plan.system.clone() {
        let text = c.display.clone();
        app[copy].ctl.on_click.set(move |app, _, _| {
            app.set_clipboard_text(&text);
            if let Some(l) = app.get_mut::<Label>(status.id()) {
                l.set_caption("The command is on the clipboard.");
            }
        });
        // Administrator install: polkit's prompt (or root), streamed here; sudo goes to the terminal.
        let (choice2, cancel2, running2) = (choice.clone(), cancel.clone(), running.clone());
        let pm = plan.manager;
        let log_buttons = (admin.id(), home.id(), copy.id());
        let open_admin = open.clone();
        app[admin].ctl.on_click.set(move |app, _, _| {
            if running2.get() {
                return;
            }
            if c.privilege.needs_terminal() {
                *choice2.borrow_mut() = Choice::Terminal(c.argv.clone());
                app[form].set_modal_result(ModalResult::Ok);
                return;
            }
            running2.set(true);
            for id in [log_buttons.0, log_buttons.1, log_buttons.2] {
                if let Some(b) = app.get_mut::<Button>(id) {
                    b.ctl.set_enabled(false);
                }
            }
            if let Some(l) = app.get_mut::<Label>(status.id()) {
                l.set_caption("Installing... (Cancel stops waiting; a started package manager finishes by itself)");
            }
            if let Some(b) = app.get_mut::<Button>(close.id()) {
                b.set_caption("Cancel");
            }
            let argv = c.argv.clone();
            let display = c.display.clone();
            let sender = app.sender();
            let cancel3 = cancel2.clone();
            let open = open_admin.clone();
            std::thread::spawn(move || {
                let s1 = sender.clone();
                let open1 = open.clone();
                let say = move |line: String| {
                    let open = open1.clone();
                    s1.queue(move |app| {
                        if !open.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Some(m) = app.get_mut::<Memo>(memo.id()) {
                            m.append(line);
                        }
                    });
                };
                say(String::new());
                say(format!("> {display}"));
                if let Some(busy) = sysdeps::run::busy_package_manager() {
                    say(format!("{busy} is running. {}", sdplan::Failure::Locked.message()));
                }
                let r = sysdeps::run::run_streaming(&argv, &[], &|l| say(l), &cancel3);
                let outcome = if r.cancelled { None } else { Some(sdplan::classify(r.code, &r.output)) };
                let still = detect::CurrentProbe;
                let _ = (&still, pm);
                let (msg, ok) = match &outcome {
                    None => ("Canceled. If the package manager had started it may still finish; Check again tells.".to_string(), false),
                    Some(sdplan::Outcome::Installed) => (if sdplan::already_installed(&r.output) { "Everything was installed already." } else { "Installed." }.to_string(), true),
                    Some(sdplan::Outcome::Failed(f)) => (f.message(), false),
                };
                sender.queue(move |app| {
                    if !open.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Some(m) = app.get_mut::<Memo>(memo.id()) {
                        m.append("");
                        m.append(msg.clone());
                    }
                    if let Some(l) = app.get_mut::<Label>(status.id()) {
                        l.set_caption(if ok { "Done: close this window; Tools > Check Dependencies shows the result." } else { "Not installed. See the text above." });
                    }
                    if let Some(b) = app.get_mut::<Button>(close.id()) {
                        b.set_caption("Close");
                    }
                });
            });
        });
    }
    let (choice3, running3) = (choice.clone(), running.clone());
    app[home].ctl.on_click.set(move |app, _, _| {
        if !running3.get() {
            *choice3.borrow_mut() = Choice::Home;
            app[form].set_modal_result(ModalResult::Ok);
        }
    });
    let (cancel4, running4) = (cancel.clone(), running.clone());
    app[close].ctl.on_click.set(move |app, _, _| {
        if running4.get() && !cancel4.load(Ordering::SeqCst) {
            // The first click while running cancels; the window closes at the next.
            cancel4.store(true, Ordering::SeqCst);
            running4.set(false);
            if let Some(l) = app.get_mut::<Label>(status.id()) {
                l.set_caption("Canceling...");
            }
        } else {
            app[form].set_modal_result(ModalResult::Cancel);
        }
    });
    app.sync();
    app.show_modal(fid);
    open.store(false, Ordering::SeqCst);
    let log: Vec<String> = app
        .get::<Memo>(memo.id())
        .map(|m| {
            m.text()
                .lines()
                .skip_while(|l| !l.starts_with("> "))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    app.destroy(form);
    let c = choice.borrow().clone();
    (c, log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysdeps::distro::{Desktop, Distro, HostFacts, OsRelease};

    #[test]
    fn the_report_lists_status_and_a_verdict() {
        let ctx = Context::new(
            Distro::from_release(
                &OsRelease::parse("PRETTY_NAME=\"Debian GNU/Linux 13\"\nID=debian\n"),
                HostFacts::default(),
            ),
            Desktop::from_env("GNOME", "wayland", true, false),
            false,
            true,
            true,
        );
        let r = check_report(
            &ctx,
            &[(Dep::Gtk3, true), (Dep::CMake, false), (Dep::Gdb, false)],
        );
        assert!(
            r.contains("Debian GNU/Linux 13, apt, Gnome on Wayland"),
            "{r}"
        );
        assert!(
            r.contains("\u{2714}  GTK 3")
                && r.contains("\u{2716}  CMake")
                && r.contains("-  GDB (optional)"),
            "{r}"
        );
        assert!(r.contains("1 required tool is missing."));
        let ok = check_report(&ctx, &[(Dep::Gtk3, true)]);
        assert!(ok.contains("Everything the IDE needs is there."));
    }
}
