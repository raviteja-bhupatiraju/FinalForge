//! Final Forge: the single-window IDE (designer, code editor with
//! rust-analyzer, builds) built on CCL.
//!
//!   cargo run                      # interactive (Win32 window on Windows, text elsewhere)
//!   cargo run -- examples/main.rfm # open a form
//!   cargo run -- C:\code\app      # open a project (its folder)
//!   cargo run -- --script "new Button 40 40" "set Caption OK" props "save /tmp/f.rfm" quit
//!   cargo run -- --stdin-commands  # the real window, driven by commands on stdin
//!   final-forge --mcp-stdio [port] # an agent's MCP connection to the running IDE
//!   final-forge --sync-ccl [folder...] # a project's CCL path to CCL_PATH (for cargo on the command line)
//!
//! Text commands (type them at the prompt in the text widgetset): see
//! `final_forge::designer::ide` – `new <Class> [x y]`, `select <Name>`,
//! `set <Prop> <value>`, `move dx dy`, `size w h`, `delete`, `undo`, `redo`,
//! `align lefts|tops|...`, `save [path]`, `open <path>`, `run`, `props`,
//! `events`, `tree`, `rfm`, `exec <menu command>`, `edit <file> [line]`,
//! plus the widgetset's own `click`, `at`, `type`, `key`, `menu` and `show`.
//!
//! `--stdin-commands` keeps the native window and reads one command per
//! line from stdin (for automated checks that must not touch the real
//! mouse or keyboard): IDE commands as above, `type <text>` and
//! `key <shortcut>` (`key Ctrl+Space`) into the focused control, `quit`.
//! After each line it prints the status-bar message.

// A windowed program: no console window opens with it.  The text modes
// (`--script`, `--stdin-commands`, `--mcp-stdio`) still read and write the
// standard streams: a pipe is inherited as it is, and a console the IDE was
// started from is attached (`ccl::startup::attach_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::BufRead;

use ccl::prelude::*;
use final_forge::designer::ide::Ide;

fn main() {
    // Started under the name `curl` (the copy of this program the IDE puts on its PATH): it is a curl made of the
    // IDE's own HTTP client, with no window and none of the IDE's start-up.
    if forge_core::httpcompat::invoked_as_curl() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(forge_core::httpcompat::run(&args));
    }
    // REL-10: `--version`, `--help` and a mistyped option answer on the console before anything else starts.
    let command_line: Vec<String> = std::env::args().skip(1).collect();
    let run = match forge_core::cli::parse(&command_line) {
        forge_core::cli::Cli::Version => {
            ccl::startup::attach_console();
            println!(
                "{} {} (build {})",
                forge_core::brand::NAME,
                env!("CARGO_PKG_VERSION"),
                forge_core::brand::BUILD_ID
            );
            return;
        }
        forge_core::cli::Cli::Help => {
            ccl::startup::attach_console();
            println!("{}", forge_core::cli::USAGE);
            return;
        }
        forge_core::cli::Cli::Unknown(a) => {
            ccl::startup::attach_console();
            eprintln!("final-forge: unknown option {a} (see --help)");
            std::process::exit(2);
        }
        forge_core::cli::Cli::Run(run) => run,
    };
    // The terminal front end (`final-forge-tui`, `--widgetset=tui`, `CCL_WIDGETSET=tui`) runs in the console it was started
    // from: a windowed program has none until it attaches the parent's.  No splash and no panic dialog there.
    // Only a build with the front end honors the request (without it the widgetset falls through to the window).
    let terminal = cfg!(feature = "tui")
        && final_forge::terminal_requested(
            &command_line,
            std::env::var("CCL_WIDGETSET").ok().as_deref(),
        );
    if terminal {
        ccl::startup::attach_parent_console();
    }
    // REL-20: the installer's `AppMutex` sees a running IDE (not the one-shot modes an agent or a script starts).
    if run.mode.is_none() {
        ccl::startup::hold_app_mutex("FinalForge.9DC3B7D1-134F-4C89-8729-BDF697E719CF");
    }
    // REL-32: installed before the splash and the start-up work, so a panic or fault there leaves a report.
    // Crash reports (interactive runs): a panic the message loop cannot
    // recover from, and a fatal exception (stack overflow, access
    // violation), leave a report and a minidump in
    // %LOCALAPPDATA%\Final Forge\crashes; the next start says so.
    let crash_dir = if run.mode.is_none() && run.script.is_empty() && !run.stdin_commands {
        final_forge::designer::ide::crash_folder()
    } else {
        None
    };
    if let Some(dir) = &crash_dir {
        // The terminal front end has no window to show a dialog in: the panic message goes to the (attached) console.
        if !terminal {
            ccl::lifecycle::install_panic_dialog(ccl::lifecycle::PanicDialogOptions {
                title: "Final Forge".into(),
                report_folder: dir.display().to_string(),
                ..Default::default()
            });
        }
        ccl::lifecycle::install_crash_handler(dir);
        // REL-31: at most 10 reports, none older than 90 days (start-up only).
        ccl::lifecycle::prune_crash_reports(dir, 10, std::time::Duration::from_secs(90 * 86_400));
    }
    // First of all: the splash screen is on the screen while the rest of the start happens (it is
    // not made for the text modes; see `splash::wanted`).
    if !terminal {
        final_forge::splash::show();
    }
    // The old product name: its environment variables still work, and its settings are copied once.
    forge_core::brand::adopt_legacy_env();
    forge_core::brand::migrate_user_data();
    // The curl shim is no longer put on the IDE's PATH (KIT-08, PKG-01, REL-24): only a Skia build gets it.
    final_forge::splash::step(0.04, "Registering languages");
    final_forge::register_languages();
    final_forge::splash::step(0.07, "Preparing the session");
    final_forge::sysdeps::session::prepare();
    final_forge::startup::begin();
    // CCL_PATH for everything the IDE starts (this CCL when it is not set).
    let ignored_ccl_path = std::env::var(final_forge::designer::codegen::CCL_PATH_VAR)
        .ok()
        .filter(|v| {
            !v.trim().is_empty() && final_forge::designer::codegen::ccl_path_from_env().is_none()
        });
    final_forge::designer::codegen::export_ccl_path();
    // REL-13: say so once when there is no CCL to build projects against, instead of cargo's error about a path on
    // someone else's machine.
    if final_forge::designer::codegen::ccl_missing() {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("ccl")))
            .map_or_else(|| "ccl".to_string(), |p| p.display().to_string());
        forge_core::brand::add_startup_note(format!(
            "CCL's source was not found beside Final Forge (expected {beside}). Projects cannot be built until Final Forge is installed again or CCL_PATH names a CCL folder."
        ));
    }
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--widgetset=qt|gtk|win32|text` (or `--widgetset qt`) is read by `default_widgetset`: not a file.
    if let Some(i) = args.iter().position(|a| a == "--widgetset") {
        args.drain(i..(i + 2).min(args.len()));
    }
    args.retain(|a| !a.starts_with("--widgetset="));
    if args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--script" | "--stdin-commands" | "--mcp-stdio" | "--sync-ccl" | "--l10n" | "--sysdeps"
        )
    }) {
        ccl::startup::attach_console();
    }
    // `--sysdeps [keys]`: the Install missing tools plan on the command line.
    if args.first().is_some_and(|a| a == "--sysdeps") {
        std::process::exit(final_forge::sysdeps::cli::run(&args[1..]));
    }
    // `--l10n pot|missing <lang>|stats|pseudo <text>|languages`: the translators' tool.
    if args.first().is_some_and(|a| a == "--l10n") {
        std::process::exit(final_forge::l10n::cli(&args[1..], |app| {
            final_forge::designer::ide::Ide::open(app, None).id()
        }));
    }
    // `--sync-ccl [folder...]`: the projects' CCL paths to CCL_PATH, for
    // builds from the command line.
    if args.first().is_some_and(|a| a == "--sync-ccl") {
        let dirs: Vec<String> = if args.len() > 1 {
            args[1..].to_vec()
        } else {
            vec![".".into()]
        };
        let ccl = final_forge::designer::codegen::ccl_path();
        if let Some(v) = ignored_ccl_path {
            eprintln!(
                "CCL_PATH ({v}) is not a CCL folder (no Cargo.toml of package ccl): using {ccl}"
            );
        }
        let mut failed = false;
        for d in dirs {
            match final_forge::designer::codegen::sync_ccl_path(std::path::Path::new(&d), true) {
                Ok(Some(_)) => println!("{d}: CCL is now {ccl}"),
                Ok(None) => println!("{d}: up to date (CCL {ccl})"),
                Err(e) => {
                    eprintln!("{d}: {e}");
                    failed = true;
                }
            }
        }
        // A script calling it must see a folder that could not be synced.
        std::process::exit(i32::from(failed));
    }
    // An agent's MCP connection to the running IDE (started when needed).
    if let Some(i) = args.iter().position(|a| a == "--mcp-stdio") {
        let port = args
            .get(i + 1)
            .and_then(|p| p.parse().ok())
            .or_else(|| {
                final_forge::designer::assistant::AssistantConfig::default_file()
                    .map(|f| final_forge::designer::assistant::AssistantConfig::load(&f).mcp_port)
                    .filter(|p| *p != 0)
            })
            .unwrap_or(final_forge::designer::assistant::MCP_PORT);
        final_forge::designer::mcp::stdio_bridge(port);
        return;
    }
    let script = run.script.clone();
    let stdin_commands = run.stdin_commands;
    let files = run.files;
    // A panic while starting: the splash goes first, or the dialog would be under it.
    {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            final_forge::splash::close();
            previous(info);
        }));
    }
    // The installed packages' libraries are copied and opened while the window is built.
    if script.is_empty()
        && !stdin_commands
        && let Some(path) = final_forge::designer::ide::default_settings_file()
    {
        final_forge::splash::step(0.09, "Opening installed packages");
        final_forge::designer::ide::prefetch_packages(&path);
    }
    let mut app = App::new(ccl::widgetsets::default_widgetset(script.clone()));
    app.title = "Final Forge".into();
    // SIGTERM and SIGHUP (`kill`, the session ending, a closed terminal) end the IDE as closing
    // its window does, so its exit sequence runs (a dev container stops); a second one ends it
    // at once.
    ccl::lifecycle::handle_term_signals(&app);
    final_forge::startup::phase("App::new (widgetset)");
    // FINAL_FORGE_FAKE_DEBUGGER: the tests' scripted debug adapter instead of a
    // real one (screenshots and demos of a debug session without a
    // debugger installed).  Debug builds and `--features fake-debugger` only: a shipped
    // release ignores the variable.
    #[cfg(any(debug_assertions, feature = "fake-debugger"))]
    if std::env::var_os("FINAL_FORGE_FAKE_DEBUGGER").is_some() {
        final_forge::debug::set_client_factory(Some(|_, notify| {
            final_forge::debug::fake::client(notify)
        }));
    }
    // View > Theme (or FINAL_FORGE_THEME), before the window exists.
    if script.is_empty() {
        final_forge::designer::ide::features::theme::apply_startup_theme(
            &mut app,
            final_forge::designer::ide::default_settings_file().as_deref(),
        );
    }
    final_forge::designer::ide::features::appearance::apply_startup(
        final_forge::designer::ide::default_settings_file().as_deref(),
    );
    final_forge::startup::phase("app + theme");
    let ide = Ide::open(&mut app, None);
    final_forge::startup::phase("Ide::open (controls, menus, features)");
    // Recent projects and the build configuration live between runs (the
    // text widgetset is for scripts and tests: no settings there).
    if script.is_empty()
        && let Some(path) = final_forge::designer::ide::default_settings_file()
    {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, path));
        final_forge::startup::phase("use_settings_file");
        if let Some(path) = final_forge::designer::assistant::AssistantConfig::default_file() {
            app.with_taken_as::<Ide, _>(ide, |app, i| i.use_assistant_file(app, path));
        }
        final_forge::startup::phase("use_assistant_file");
    }
    if let Some(dir) = &crash_dir {
        let earlier = ccl::lifecycle::unseen_crash_reports(dir).into_iter().next();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.watch_faults(app, earlier));
    }
    // A project folder or files to open (REL-10: every file argument, not only the first).
    if !files.is_empty() {
        let is_workspace = |p: &std::path::Path| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(final_forge::designer::roots::EXTENSION))
        };
        // The first folder or workspace file is the project; every other path is opened in a tab.
        let project = files.iter().position(|f| {
            let p = std::path::Path::new(f);
            is_workspace(p) || p.is_dir()
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            if let Some(k) = project {
                let p = std::path::PathBuf::from(&files[k]);
                // A `.code-workspace` file opens its folders together.
                if is_workspace(&p) {
                    i.open_workspace_file(app, &p);
                } else {
                    i.open_project_dir(app, &p);
                }
            }
            for (k, f) in files.iter().enumerate() {
                if Some(k) == project {
                    continue;
                }
                let p = std::path::PathBuf::from(f);
                if k > 0 && !p.exists() {
                    i.set_status(app, format!("Cannot open {}: not found", p.display()));
                    continue;
                }
                i.open_file(app, &p, None);
            }
        });
    } else if script.is_empty() && !stdin_commands {
        // Nothing asked for: nothing opens (the Start page shows), unless the user turned the restore on.
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.restores_on_start() && i.restore_session(app)
        });
    }
    final_forge::startup::phase("open project / restore session");
    if stdin_commands {
        let sender = app.sender();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                sender.queue(move |app| {
                    stdin_command(app, ide, ccl::widgetsets::text::input_line(&line))
                });
            }
        });
    }
    final_forge::startup::phase("entering app.run");
    final_forge::splash::finish();
    app.run();
    // The IDE (and its language servers) goes with the app; servers still
    // shutting down get a moment, then are killed.
    drop(app);
    final_forge::lsp::reap_servers(std::time::Duration::from_millis(500));
    // Background builds (packages) end with the IDE.
    final_forge::workflow::process_tree::end_all();
}

/// One `--stdin-commands` line.
fn stdin_command(app: &mut App, ide: Handle<Ide>, line: &str) {
    let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
    match cmd {
        "" => return,
        "quit" => {
            app.terminate();
            return;
        }
        // Keys go through the application's routing, as typed keys do.
        "type" => {
            for ch in arg.chars() {
                app.key_press(ch);
                app.pump(1);
            }
        }
        // `key Ctrl+K Ctrl+C`: a chord is its two strokes.
        "key" => match ShortCut::parse(arg) {
            Some(ShortCut {
                key: Some(k),
                shift,
                then,
            }) => {
                app.key_down(k, shift);
                if let Some((k2, s2)) = then {
                    app.pump(1);
                    app.key_down(k2, s2);
                }
            }
            _ => eprintln!("bad key '{arg}'"),
        },
        _ => app.run_command(line.to_string()),
    }
    app.pump(1);
    let status = app
        .get::<Ide>(ide)
        .map(|i| i.last_message.clone())
        .unwrap_or_default();
    println!("> {line}: {status}");
}
