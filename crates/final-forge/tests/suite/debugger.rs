//! The debugger in the IDE, headless, against the scripted DAP adapter
//! (`final_forge::debug::fake`): breakpoints in the gutter and the
//! Breakpoints pane, a session that stops, shows the call stack, locals,
//! watches and hover values, evaluates in the Debug Console, steps,
//! continues and ends; the keyboard schemes; the Debug menu.  A last test
//! debugs a real program with a real adapter when one is installed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::TextPos;
use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::debug::{self, fake};
use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
use final_forge::designer::ide::features::{self, GutterGlyph};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, IdeEvent};

/// The adapter the real-adapter tests use: `RS_DEBUG_ADAPTER` (`codelldb`,
/// `lldb-dap`, `gdb`) when set, else the first installed.
fn adapter_under_test(kinds: &[debug::AdapterKind]) -> Option<debug::Adapter> {
    match std::env::var("RS_DEBUG_ADAPTER")
        .ok()
        .filter(|v| !v.is_empty())
    {
        Some(id) => {
            let kind = debug::AdapterKind::by_id(&id).unwrap_or_else(|| {
                panic!("RS_DEBUG_ADAPTER={id}: not an adapter (codelldb, lldb-dap, gdb)")
            });
            Some(
                debug::adapters::find(kind, "")
                    .unwrap_or_else(|| panic!("RS_DEBUG_ADAPTER={id}: not installed")),
            )
        }
        None => debug::adapters::find_first(kinds, None, &|_| String::new()),
    }
}

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    // The IDE debugs with the adapter under test (its preference).
    if let Ok(id) = std::env::var("RS_DEBUG_ADAPTER") {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_feature_setting(app, dbg::SET_ADAPTER, id)
        });
    }
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_debug_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 42;\n    let v = vec![1, 2, 3];\n    println!(\"{x} {}\", v.len());\n    let y = x + 1;\n    println!(\"{y}\");\n}\n").unwrap();
    dir
}

fn with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App) -> R,
) -> R {
    features::with_feature::<DebugFeature, _>(app, ide.id(), f)
        .expect("the debug feature is installed")
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
}

/// Pumps until `cond` holds (or `secs` pass).
fn wait_for(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    cond: impl Fn(&DebugFeature, &App) -> bool,
) {
    let t = Instant::now();
    loop {
        app.pump(2);
        with(app, ide, |f, ide, app| f.poll(ide, app));
        if cond(app[ide].feature::<DebugFeature>().unwrap(), app) {
            return;
        }
        if t.elapsed() > Duration::from_secs(secs) {
            let f = app[ide].feature::<DebugFeature>().unwrap();
            panic!(
                "timed out waiting for {what}; phase {:?}; status {:?}; disassembly {:?}; console {:?}",
                f.phase,
                app[ide].last_message,
                f.disassembly_text(app)
                    .map(|t| t.lines().take(8).collect::<Vec<_>>().join(" / ")),
                f.console_lines(app)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn menu_captions(app: &App, container: ComponentId) -> Vec<String> {
    app.menu_items(container)
        .iter()
        .map(|i| app[Handle::<MenuItem>::from_id(*i)].plain_caption())
        .collect()
}

/// The captions of a menu and of its submenus.
fn menu_tree_captions(app: &App, container: ComponentId) -> Vec<String> {
    app.menu_items(container)
        .iter()
        .flat_map(|i| {
            std::iter::once(app[Handle::<MenuItem>::from_id(*i)].plain_caption())
                .chain(menu_tree_captions(app, *i))
        })
        .collect()
}

#[test]
fn breakpoints_session_panes_and_hover_with_the_scripted_adapter() {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let dir = project("dbgfake");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(1, 4))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();

    // The Debug menu, between Run and Project, with its keys.
    let menu = app[ide].form.menu().unwrap();
    let tops = menu_captions(&app, menu);
    let (run, debug_at) = (
        tops.iter().position(|t| t == "Run").unwrap(),
        tops.iter().position(|t| t == "Debug").unwrap(),
    );
    assert_eq!(debug_at, run + 1, "{tops:?}");
    let dm = *app
        .menu_items(menu)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == "Debug")
        .unwrap();
    let items = menu_tree_captions(&app, dm);
    for c in [
        "Start Debugging",
        "Step Over",
        "Step Into",
        "Step Out",
        "Run to Cursor",
        "Toggle Breakpoint",
        "Breakpoint Properties...",
        "Add Watch...",
        "Attach to Process...",
        "Windows",
        "Debugger Setup...",
    ] {
        assert!(items.iter().any(|i| i == c), "{c} in {items:?}");
    }
    let key = |app: &App, id: &'static str| {
        app[ide]
            .shortcut_of(IdeCommand::Ext(ExtCommand(id)))
            .to_string()
    };
    assert_eq!(
        (
            key(&app, dbg::TOGGLE_BP).as_str(),
            key(&app, dbg::STEP_OVER).as_str(),
            key(&app, dbg::STEP_INTO).as_str(),
            key(&app, dbg::START).as_str()
        ),
        ("F5", "F8", "F7", "Shift+F9")
    );
    assert_eq!(app[ide].shortcut_of(IdeCommand::RunApp).to_string(), "F9");

    // Empty states say what to do.
    let rows = with(&mut app, ide, |f, _, app| {
        (
            f.breakpoint_rows(app),
            f.watch_rows(app),
            f.locals_rows(app),
        )
    });
    assert!(rows.0[0].starts_with("No breakpoints."), "{:?}", rows.0);
    assert!(rows.1[0].starts_with("No watches."), "{:?}", rows.1);
    assert!(
        rows.2
            .iter()
            .any(|(_, t)| t.contains("Start Debugging (Shift+F9)")),
        "{:?}",
        rows.2
    );

    // F5 (Toggle Breakpoint) on line 2: a red dot, a row, a file.
    exec(&mut app, ide, dbg::TOGGLE_BP);
    let marks = app[editor].gutter_marks_at(1);
    assert_eq!(marks.len(), 1);
    assert_eq!(
        (marks[0].0.as_str(), marks[0].1.glyph),
        ("debug", GutterGlyph::Dot)
    );
    let rows = with(&mut app, ide, |f, _, app| f.breakpoint_rows(app));
    assert_eq!(rows, ["src/main.rs:2"]);
    assert!(dir.join(".forge").join("debug.json").is_file());
    // A gutter click on the glyph margin toggles too.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(
            app,
            &IdeEvent::GutterClicked {
                path: &main,
                line: 4,
                button: MouseButton::Left,
                area: features::GutterArea::Glyph,
                marks: &[],
            },
        );
    });
    assert_eq!(with(&mut app, ide, |f, _, _| f.state.breakpoints.len()), 2);
    // A condition makes it a diamond.
    let id = with(&mut app, ide, |f, _, _| {
        f.state.breakpoints.at(&main, 4).unwrap().id
    });
    with(&mut app, ide, |f, ide, app| {
        f.set_breakpoint_properties(ide, app, id, true, ("x > 1", "", ""))
    });
    assert_eq!(
        app[editor].gutter_marks_at(4)[0].1.glyph,
        GutterGlyph::Diamond
    );
    assert!(with(&mut app, ide, |f, _, app| f.breakpoint_rows(app))[1].contains("when x > 1"));
    // A watch.
    with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, "x"));
    assert_eq!(
        with(&mut app, ide, |f, _, app| f.watch_rows(app)),
        ["x   (evaluated when the program is paused)"]
    );

    // Debug: the fake stops at the first breakpoint (line 2).
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the stop", |f, app| {
        f.phase == Phase::Paused
            && !f.locals_rows(app).is_empty()
            && f.watch_rows(app).iter().any(|w| w.contains("42"))
    });
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.stop_reason, "breakpoint");
    assert!(
        f.console_lines(&app).iter().any(|l| l == "hello"),
        "{:?}",
        f.console_lines(&app)
    );
    assert!(
        f.stack_rows(&app)
            .iter()
            .any(|r| r.contains("fake::main") && r.contains("main.rs:2")),
        "{:?}",
        f.stack_rows(&app)
    );
    assert!(
        f.stack_rows(&app)
            .iter()
            .any(|r| r.contains("std::rt::lang_start") && r.contains("(no source)"))
    );
    let locals: Vec<String> = f.locals_rows(&app).into_iter().map(|(_, t)| t).collect();
    assert_eq!(
        locals,
        ["x = 42   (i32)", "v = Vec(3)   (alloc::vec::Vec<i32>)"]
    );
    assert_eq!(f.watch_rows(&app), ["x = 42   (i32)"]);
    // The execution point: an arrow and a yellow line, the breakpoint dot.
    let marks: Vec<GutterGlyph> = app[editor]
        .gutter_marks_at(1)
        .iter()
        .map(|(_, m)| m.glyph)
        .collect();
    assert!(
        marks.contains(&GutterGlyph::Arrow) && marks.contains(&GutterGlyph::Dot),
        "{marks:?}"
    );
    assert!(app[editor].line_background(1).is_some());
    // The adapter verified the breakpoints.
    assert!(
        f.state
            .breakpoints
            .all()
            .iter()
            .all(|b| b.verified == Some(true))
    );

    // Expanding v shows its elements.
    assert!(with(&mut app, ide, |f, _, app| f
        .expand_local(app, "v = Vec(3)   (alloc::vec::Vec<i32>)")));
    wait_for(&mut app, ide, 5, "v's children", |f, app| {
        f.locals_rows(app).len() == 5
    });
    let rows = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .locals_rows(&app);
    assert_eq!(rows[2], (1, "[0] = 1   (i32)".to_string()));

    // Hover: x's value in the editor's hover.
    with(&mut app, ide, |f, ide, app| {
        f.hover(ide, app, main.clone(), TextPos::new(1, 8))
    });
    wait_for(&mut app, ide, 5, "the hover", |_, app| {
        app[editor].hover_visible()
    });
    assert!(
        app[editor]
            .hover_lines()
            .iter()
            .any(|l| l.contains("x") && l.contains("42")),
        "{:?}",
        app[editor].hover_lines()
    );

    // The Debug Console evaluates.
    with(&mut app, ide, |f, ide, app| {
        f.console_evaluate(ide, app, "x + 1")
    });
    wait_for(&mut app, ide, 5, "the evaluation", |f, app| {
        f.console_lines(app)
            .iter()
            .any(|l| l.starts_with("x + 1 = 43"))
    });
    with(&mut app, ide, |f, ide, app| {
        f.console_evaluate(ide, app, "nope")
    });
    wait_for(&mut app, ide, 5, "the error", |f, app| {
        f.console_lines(app).iter().any(|l| l.starts_with("nope:"))
    });

    // Step Over (F8): the next line.
    exec(&mut app, ide, dbg::STEP_OVER);
    wait_for(&mut app, ide, 5, "the step", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 3)
    });
    assert!(
        app[editor]
            .gutter_marks_at(2)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
    );
    assert!(
        !app[editor]
            .gutter_marks_at(1)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
    );

    // Continue: the conditional breakpoint on line 5 stops.
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 5, "the second stop", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 5)
    });
    // Continue to the end.
    exec(&mut app, ide, dbg::START);
    wait_for(&mut app, ide, 5, "the end", |f, _| {
        f.phase == Phase::Idle && f.session.is_none()
    });
    let f = app[ide].feature::<DebugFeature>().unwrap();
    let console = f.console_lines(&app);
    assert!(
        console.iter().any(|l| l == "bye")
            && console.iter().any(|l| l.contains("exited with code 0")),
        "{console:?}"
    );
    assert!(
        !app[editor]
            .gutter_marks_at(4)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
    );
    assert!(
        f.locals_rows(&app)
            .iter()
            .any(|(_, t)| t.contains("appear here")),
        "back to the empty state"
    );

    // Run to Cursor while paused, and Stop.
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the stop", |f, _| {
        f.phase == Phase::Paused
    });
    // The debug layout: the debugger's panes, the editing ones put away.
    use final_forge::designer::ide::layout::LayoutMode;
    assert_eq!(app[ide].layout_mode(), LayoutMode::Debug);
    assert!(
        app[ide].pane_visible(&app, dbg::PAGE_LOCALS)
            && app[ide].pane_visible(&app, dbg::PAGE_STACK)
            && !app[ide].pane_visible(&app, "problems")
    );
    // Run > Program Reset (Ctrl+F2) stops the session (the debugger claims it).
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ProgramReset));
    wait_for(&mut app, ide, 5, "the stop", |f, _| f.phase == Phase::Idle);
    assert_eq!(app[ide].layout_mode(), LayoutMode::Edit);
    assert!(
        !app[ide].pane_visible(&app, dbg::PAGE_LOCALS) && app[ide].pane_visible(&app, "problems"),
        "the editing layout is back"
    );

    // Breakpoints persist with the project.
    with(&mut app, ide, |f, ide, app| {
        f.delete_all_breakpoints(ide, app)
    });
    assert!(
        !dir.join(".forge").join("debug.json").exists()
            || with(&mut app, ide, |f, _, _| !f.state.watches.is_empty())
    );
    debug::set_client_factory(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave two, against the scripted adapter: inline values, Threads and
/// Modules, values edited in Locals, Set Next Statement, the Disassembly
/// (stepping by instruction), the Memory view, a data breakpoint, a
/// function breakpoint, Exception Settings, the console's completions and
/// history, a breakpoint's row edited in place; and where each is found.
#[test]
fn reverse_execution_and_frame_restart_refresh_the_source_and_variables() {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let menu = app[ide].form.menu().unwrap();
    let debug_menu = *app
        .menu_items(menu)
        .iter()
        .find(|id| app[Handle::<MenuItem>::from_id(**id)].plain_caption() == "Debug")
        .unwrap();
    let enabled = |app: &App, caption: &str| {
        let item = *app
            .menu_items(debug_menu)
            .iter()
            .find(|id| app[Handle::<MenuItem>::from_id(**id)].plain_caption() == caption)
            .unwrap();
        app[Handle::<MenuItem>::from_id(item)].enabled()
    };
    for caption in ["Step Back", "Reverse Continue", "Restart Frame"] {
        assert!(!enabled(&app, caption));
    }
    let dir = project("dbgreverse");
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &dir));
        assert!(i.open_file(app, &main, Some(TextPos::new(3, 4))));
    });
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3);
        f.add_watch(ide, app, "x");
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        );
    });
    wait_for(&mut app, ide, 5, "initial stop", |f, app| {
        f.phase == Phase::Paused
            && f.frames.first().is_some_and(|fr| fr.line == 4)
            && f.locals_rows(app).len() == 2
    });
    let editor = app[ide].editor_of(&main).unwrap();
    for caption in ["Step Back", "Reverse Continue", "Restart Frame"] {
        assert!(enabled(&app, caption));
    }
    with(&mut app, ide, |f, ide, app| {
        f.frames[0].can_restart = Some(false);
        f.update_commands(ide, app);
    });
    assert!(!enabled(&app, "Restart Frame"));
    with(&mut app, ide, |f, ide, app| {
        f.frames[0].can_restart = None;
        f.update_commands(ide, app);
    });
    for (command, line) in [
        (dbg::STEP_OVER, 5),
        (dbg::STEP_BACK, 4),
        (dbg::STEP_OVER, 5),
        (dbg::REVERSE_CONTINUE, 4),
        (dbg::RESTART_FRAME, 1),
    ] {
        exec(&mut app, ide, command);
        wait_for(&mut app, ide, 5, command, |f, app| {
            f.phase == Phase::Paused
                && f.frames.first().is_some_and(|fr| fr.line == line)
                && f.locals_rows(app).len() == 2
                && !f.inline_vars.is_empty()
        });
        assert!(
            app[editor]
                .gutter_marks_at(line - 1)
                .iter()
                .any(|(_, mark)| mark.glyph == GutterGlyph::Arrow)
        );
    }
    with(&mut app, ide, |f, _, _| {
        f.session
            .as_mut()
            .unwrap()
            .set_expression("x", "77", Some(1000), u64::MAX);
    });
    wait_for(
        &mut app,
        ide,
        5,
        "adapter-invalidated variables",
        |f, app| {
            f.locals_rows(app).iter().any(|(_, row)| row.contains("77"))
                && f.watch_rows(app).iter().any(|row| row.contains("77"))
                && f.inline_vars
                    .iter()
                    .any(|(name, value)| name == "x" && value == "77")
        },
    );
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "stop", |f, _| !f.is_active());
    debug::set_client_factory(None);
}

#[test]
fn scripted_adapter_shows_inline_values_threads_memory_and_disassembly() {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let dir = project("dbgwave2");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(3, 4))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();

    // Discoverable: the Debug menu, its Windows and Breakpoints
    // submenus, with keys.
    let menu = app[ide].form.menu().unwrap();
    let dm = *app
        .menu_items(menu)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == "Debug")
        .unwrap();
    let items = menu_tree_captions(&app, dm);
    for c in [
        "Set Next Statement",
        "Step Over Instruction",
        "Exception Settings...",
        "Go To Disassembly",
        "Show Inline Values",
        "Breakpoints",
        "New Function Breakpoint...",
        "Download Debug Adapter (CodeLLDB)...",
    ] {
        assert!(items.iter().any(|i| i.starts_with(c)), "{c} in {items:?}");
    }
    assert!(
        items
            .iter()
            .any(|i| i.contains("Set Next Statement") && i.contains("Shift+Ctrl+F10")),
        "its key is shown: {items:?}"
    );
    let windows = *app
        .menu_items(dm)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == "Windows")
        .unwrap();
    let w = menu_captions(&app, windows);
    for c in ["Threads", "Modules", "Memory", "Disassembly"] {
        assert!(w.iter().any(|i| i == c), "{c} in {w:?}");
    }
    let key = |app: &App, id: &'static str| {
        app[ide]
            .shortcut_of(IdeCommand::Ext(ExtCommand(id)))
            .to_string()
    };
    // Delphi's keys (the IDE layer's default profile): CPU, Memory 1.
    assert_eq!(
        (
            key(&app, dbg::SHOW_DISASSEMBLY).as_str(),
            key(&app, dbg::EXCEPTIONS).as_str(),
            key(&app, dbg::SHOW_MEMORY).as_str()
        ),
        ("Ctrl+Alt+C", "", "Ctrl+Alt+E")
    );

    // A breakpoint on line 4 and a watch; debug: it stops there.
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3)
    });
    with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, "x"));
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the stop", |f, app| {
        f.phase == Phase::Paused && f.locals_rows(app).len() == 2 && !f.inline_vars.is_empty()
    });

    // 1. Inline values at the end of the lines that name the locals.
    let hints = with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main));
    // (Line 4's `println!("{x} {}", v.len())` names x in its format string.)
    assert_eq!(
        hints,
        [
            (1, "x = 42".to_string()),
            (2, "v = Vec(3)".to_string()),
            (3, "x = 42, v = Vec(3)".to_string())
        ]
    );
    assert!(
        app[editor]
            .ghost_texts_at(1)
            .iter()
            .any(|g| g.text.contains("x = 42")),
        "the editor shows them"
    );
    exec(&mut app, ide, dbg::INLINE_VALUES);
    assert!(
        with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main)).is_empty(),
        "turned off"
    );
    exec(&mut app, ide, dbg::INLINE_VALUES);
    assert_eq!(
        with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main)).len(),
        3
    );

    // 4. Threads and Modules.
    exec(&mut app, ide, dbg::SHOW_THREADS);
    let rows = with(&mut app, ide, |f, _, app| f.thread_rows(app));
    assert!(
        rows.iter()
            .any(|r| r.starts_with("> main  (id 1)") && r.contains("fake::main"))
            && rows.iter().any(|r| r.contains("worker  (id 2)")),
        "{rows:?}"
    );
    with(&mut app, ide, |f, ide, app| f.switch_thread(ide, app, 2));
    wait_for(&mut app, ide, 5, "thread 2's stack", |f, _| {
        f.frames.first().is_some_and(|fr| fr.name == "fake::worker")
    });
    with(&mut app, ide, |f, ide, app| f.switch_thread(ide, app, 1));
    wait_for(&mut app, ide, 5, "thread 1's stack", |f, app| {
        f.frames.first().is_some_and(|fr| fr.name == "fake::main") && f.locals_rows(app).len() == 2
    });
    exec(&mut app, ide, dbg::SHOW_MODULES);
    wait_for(&mut app, ide, 5, "the modules", |f, app| {
        f.module_rows(app)
            .iter()
            .any(|r| r.starts_with("fake.exe") && r.contains("Symbols loaded"))
    });

    // 3. Edit a value in Locals: x = 7; the watch and the inline values follow.
    let node = with(&mut app, ide, |f, _, _| f.local_node("x")).unwrap();
    with(&mut app, ide, |f, ide, app| {
        f.value_edited(
            ide,
            app,
            dbg::Pane::Locals,
            node,
            "x = 42   (i32)",
            "x = 7   (i32)",
        )
    });
    wait_for(&mut app, ide, 5, "the new value", |f, app| {
        f.locals_rows(app).iter().any(|(_, t)| t == "x = 7   (i32)")
            && f.watch_rows(app).iter().any(|w| w.starts_with("x = 7"))
    });
    assert!(
        with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main))
            .contains(&(1, "x = 7".to_string()))
    );
    // A refused value: the row goes back.
    with(&mut app, ide, |f, ide, app| {
        f.value_edited(ide, app, dbg::Pane::Locals, node, "x = 7   (i32)", "seven")
    });
    wait_for(&mut app, ide, 5, "the old value back", |_, app| {
        app[ide].last_message.contains("was not changed")
    });
    assert!(
        with(&mut app, ide, |f, _, app| f.locals_rows(app))
            .iter()
            .any(|(_, t)| t == "x = 7   (i32)")
    );

    // 2. Set Next Statement: the caret's line (5) runs next.
    app[editor].set_caret(TextPos::new(4, 4), false);
    exec(&mut app, ide, dbg::SET_NEXT);
    wait_for(&mut app, ide, 5, "the move", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 5)
    });
    assert!(
        app[editor]
            .gutter_marks_at(4)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
    );

    // 4. Disassembly: the frame's instructions with its source lines; a
    // step while it is in front goes by instruction.
    exec(&mut app, ide, dbg::SHOW_DISASSEMBLY);
    wait_for(&mut app, ide, 5, "the disassembly", |f, app| {
        f.disassembly_text(app)
            .is_some_and(|t| t.contains("nop") && t.contains("main.rs:5  let y = x + 1;"))
            && f.disassembly_ip_row(app).is_some()
    });
    let text = with(&mut app, ide, |f, _, app| f.disassembly_text(app)).unwrap();
    assert!(
        text.lines()
            .any(|l| l.contains("0000000140001040") && l.contains("90 90 90 90")),
        "{text}"
    );
    let row = with(&mut app, ide, |f, _, app| f.disassembly_ip_row(app)).unwrap();
    assert!(text.lines().nth(row).unwrap().contains("0000000140001040"));
    exec(&mut app, ide, dbg::STEP_OVER);
    wait_for(&mut app, ide, 5, "an instruction step", |f, _| {
        f.phase == Phase::Paused
            && f.frames
                .first()
                .is_some_and(|fr| fr.instruction_pointer.as_deref() == Some("0x140001044"))
    });
    assert_eq!(
        app[ide].feature::<DebugFeature>().unwrap().frames[0].line,
        5,
        "the same line"
    );
    wait_for(&mut app, ide, 5, "the arrow moving", |f, app| {
        f.disassembly_ip_row(app)
            .zip(f.disassembly_text(app))
            .is_some_and(|(r, t)| {
                t.lines()
                    .nth(r)
                    .is_some_and(|l| l.contains("0000000140001044"))
            })
    });

    // 4. Memory: View Memory of v (its heap buffer: the elements, not the
    // Vec at 0x7FF0); an address typed.
    with(&mut app, ide, |f, _, app| assert!(f.select_local(app, "v")));
    exec(&mut app, ide, dbg::VIEW_MEMORY);
    wait_for(&mut app, ide, 5, "the memory", |f, _| {
        f.memory_rows()
            .first()
            .is_some_and(|r| r.starts_with("0000000000002000") && r.ends_with("Hello, memory!.."))
    });
    assert!(
        app[ide].last_message.contains("v's heap buffer"),
        "{}",
        app[ide].last_message
    );
    with(&mut app, ide, |f, ide, app| f.memory_go(ide, app, "&v"));
    wait_for(&mut app, ide, 5, "the Vec itself", |f, _| {
        f.memory_rows()
            .first()
            .is_some_and(|r| r.starts_with("0000000000007FF0"))
    });
    with(&mut app, ide, |f, ide, app| f.memory_go(ide, app, "0x3000"));
    wait_for(&mut app, ide, 5, "the typed address", |f, _| {
        f.memory_rows()
            .first()
            .is_some_and(|r| r.starts_with("0000000000003000  00 01 02"))
    });
    assert_eq!(
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .memory_rows()
            .len(),
        16
    );

    // 6. Break When Value Changes on x: a data breakpoint, listed; it stops.
    with(&mut app, ide, |f, _, app| assert!(f.select_local(app, "x")));
    exec(&mut app, ide, dbg::DATA_BP);
    wait_for(&mut app, ide, 5, "the data breakpoint", |f, app| {
        f.breakpoint_rows(app)
            .iter()
            .any(|r| r.starts_with("Data: x changes  (x (4 bytes))"))
            && f.data_bps.iter().all(|d| d.verified == Some(true))
    });
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 5, "the value change", |f, _| {
        f.phase == Phase::Paused && f.stop_reason == "data breakpoint"
    });

    // 7. A function breakpoint; a breakpoint's row edited in place.
    with(&mut app, ide, |f, ide, app| {
        f.add_function_breakpoint(ide, app, "fake::helper")
    });
    let rows = with(&mut app, ide, |f, _, app| f.breakpoint_rows(app));
    assert!(
        rows.iter().any(|r| r == "Function: fake::helper"),
        "{rows:?}"
    );
    let saved = std::fs::read_to_string(dir.join(".forge").join("debug.json")).unwrap();
    assert!(saved.contains("fake::helper"), "{saved}");
    let id = with(&mut app, ide, |f, _, _| {
        f.state.breakpoints.at(&main, 3).unwrap().id
    });
    with(&mut app, ide, |f, ide, app| {
        f.breakpoint_row_edited(ide, app, id, "src/main.rs:4  when x > 1  hit count 2")
    });
    let b = with(&mut app, ide, |f, _, _| {
        f.state.breakpoints.get(id).cloned().unwrap()
    });
    assert_eq!(
        (b.condition.as_str(), b.hit_condition.as_str()),
        ("x > 1", "2")
    );

    // 5. Exception Settings: the adapter's filters were kept; a choice persists.
    let known = with(&mut app, ide, |f, _, _| f.state.known_filters.clone());
    assert_eq!(
        known.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(),
        ["Rust: on panic", "C++: on throw"]
    );
    with(&mut app, ide, |f, ide, app| {
        f.apply_exception_settings(
            ide,
            app,
            vec![final_forge::debug::ExceptionSetting {
                filter: "cpp_throw".into(),
                enabled: true,
                condition: "std::bad_alloc".into(),
            }],
            true,
        )
    });
    let saved = std::fs::read_to_string(dir.join(".forge").join("debug.json")).unwrap();
    assert!(
        saved.contains("\"cpp_throw\"")
            && saved.contains("std::bad_alloc")
            && saved.contains("exceptionFilters"),
        "{saved}"
    );

    // 8. The console: completions in a list, history with Up.
    with(&mut app, ide, |f, _, app| f.set_console_input(app, "v"));
    with(&mut app, ide, |f, ide, app| f.request_completions(ide, app));
    wait_for(&mut app, ide, 5, "the completions", |f, app| {
        f.completion_rows(app) == ["v", "vec_len"]
    });
    with(&mut app, ide, |f, ide, app| {
        f.console_key(ide, app, "list-down");
        f.console_key(ide, app, "accept");
    });
    assert_eq!(
        with(&mut app, ide, |f, _, app| f.console_input_text(app)),
        "vec_len"
    );
    with(&mut app, ide, |f, _, app| f.set_console_input(app, "x + 1"));
    with(&mut app, ide, |f, ide, app| {
        f.console_key(ide, app, "evaluate")
    });
    wait_for(&mut app, ide, 5, "the evaluation", |f, app| {
        f.console_lines(app)
            .iter()
            .any(|l| l.starts_with("x + 1 = 8"))
    });
    with(&mut app, ide, |f, ide, app| f.console_key(ide, app, "back"));
    assert_eq!(
        with(&mut app, ide, |f, _, app| f.console_input_text(app)),
        "x + 1"
    );

    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "the end", |f, _| f.phase == Phase::Idle);
    let f = app[ide].feature::<DebugFeature>().unwrap();
    // The project keeps the data breakpoint; the next session sets it again.
    assert!(
        f.data_bps.len() == 1 && !f.data_bps[0].armed() && f.inline_vars.is_empty(),
        "{:?}",
        f.data_bps
    );
    assert!(
        with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main)).is_empty(),
        "the inline values go with the session"
    );
    debug::set_client_factory(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave three, against the scripted adapter: the execution arrow dragged
/// in the gutter (Set Next Statement), instruction breakpoints set in the
/// Disassembly, memory written from the Memory view, data breakpoints kept
/// by the project and set again in the next session.
#[test]
fn scripted_adapter_supports_arrow_drag_instruction_breakpoints_memory_writes_and_kept_data_breakpoints()
 {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let dir = project("dbgwave3");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(3, 4))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3)
    });
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the stop", |f, app| {
        f.phase == Phase::Paused && f.locals_rows(app).len() == 2
    });

    // 1. The arrow is draggable; dropped on line 6, that line runs next.
    let arrow = app[editor]
        .gutter_marks_at(3)
        .into_iter()
        .find(|(_, m)| m.glyph == GutterGlyph::Arrow)
        .map(|(_, m)| m.clone())
        .unwrap();
    assert!(
        arrow.draggable && arrow.tooltip.contains("drag it"),
        "{arrow:?}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(
            app,
            &IdeEvent::GutterDragged {
                path: &main,
                layer: dbg::LAYER,
                tag: arrow.tag,
                from: 3,
                to: 5,
            },
        )
    });
    wait_for(&mut app, ide, 5, "the move", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 6)
    });
    assert!(
        app[editor]
            .gutter_marks_at(5)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
    );
    // The stop after Set Next Statement reads as one, never as "paused ()".
    assert_eq!(
        app[ide].feature::<DebugFeature>().unwrap().stop_reason,
        "set next statement"
    );
    assert!(
        app[ide]
            .last_message
            .contains("Paused (set next statement)")
            && !app[ide].last_message.contains("()"),
        "{}",
        app[ide].last_message
    );
    // A drag from a line the arrow is not on moves nothing.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(
            app,
            &IdeEvent::GutterDragged {
                path: &main,
                layer: dbg::LAYER,
                tag: 0,
                from: 1,
                to: 2,
            },
        )
    });
    app.pump(2);
    assert_eq!(
        app[ide].feature::<DebugFeature>().unwrap().frames[0].line,
        6
    );

    // 2. An instruction breakpoint, two instructions on in the Disassembly:
    // listed, drawn, and Continue stops there.
    exec(&mut app, ide, dbg::SHOW_DISASSEMBLY);
    wait_for(&mut app, ide, 5, "the disassembly", |f, app| {
        f.disassembly_ip_row(app).is_some()
    });
    let text = with(&mut app, ide, |f, _, app| f.disassembly_text(app)).unwrap();
    let row = text
        .lines()
        .position(|l| l.contains("0000000140001058"))
        .unwrap();
    with(&mut app, ide, |f, ide, app| {
        f.toggle_instruction_breakpoint_row(ide, app, row)
    });
    wait_for(&mut app, ide, 5, "the instruction breakpoint", |f, _| {
        f.instr_bps
            .first()
            .is_some_and(|b| b.verified == Some(true))
    });
    let rows = with(&mut app, ide, |f, _, app| f.breakpoint_rows(app));
    assert!(
        rows.iter()
            .any(|r| r.starts_with("Instruction: 0x140001058  main.rs:6")
                && r.contains("fake::main")),
        "{rows:?}"
    );
    let disasm = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .disasm
        .as_ref()
        .unwrap()
        .editor;
    assert!(
        app[disasm]
            .gutter_marks_at(row)
            .iter()
            .any(|(_, m)| m.glyph == GutterGlyph::Dot),
        "the dot"
    );
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 5, "the instruction stop", |f, _| {
        f.phase == Phase::Paused
            && f.stop_reason == "instruction breakpoint"
            && f.frames
                .first()
                .is_some_and(|fr| fr.instruction_pointer.as_deref() == Some("0x140001058"))
    });
    // F5 in the Disassembly removes it again.
    let disasm_row = with(&mut app, ide, |f, _, app| f.disassembly_ip_row(app)).unwrap();
    app[disasm].set_caret(TextPos::new(disasm_row, 0), false);
    exec(&mut app, ide, dbg::TOGGLE_BP);
    assert!(
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .instr_bps
            .is_empty()
    );

    // 3. Write memory: the view shows the new bytes.
    with(&mut app, ide, |f, ide, app| f.memory_go(ide, app, "0x2000"));
    wait_for(&mut app, ide, 5, "the memory", |f, _| {
        f.memory_rows()
            .first()
            .is_some_and(|r| r.ends_with("Hello, memory!.."))
    });
    with(&mut app, ide, |f, ide, app| {
        f.write_memory_at(ide, app, 0x2000, b"Howdy")
    });
    wait_for(&mut app, ide, 5, "the written bytes", |f, _| {
        f.memory_rows().first().is_some_and(|r| {
            r.starts_with("0000000000002000  48 6F 77 64 79") && r.ends_with("Howdy, memory!..")
        })
    });
    assert!(
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .console_lines(&app)
            .iter()
            .any(|l| l == "Wrote 5 bytes at 0x2000.")
    );

    // 4. A data breakpoint on x: the project keeps it (with its function).
    with(&mut app, ide, |f, _, app| assert!(f.select_local(app, "x")));
    exec(&mut app, ide, dbg::DATA_BP);
    wait_for(&mut app, ide, 5, "the data breakpoint", |f, _| {
        f.data_bps.first().is_some_and(|d| d.verified == Some(true))
    });
    let saved = final_forge::debug::DebugState::load(&dir);
    assert_eq!(
        saved
            .data
            .iter()
            .map(|d| (d.name.as_str(), d.function.as_deref()))
            .collect::<Vec<_>>(),
        [("x", Some("fake::main"))]
    );
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "the end", |f, _| f.phase == Phase::Idle);
    let rows = with(&mut app, ide, |f, _, app| f.breakpoint_rows(app));
    assert!(
        rows.iter()
            .any(|r| r == "Data: x changes  (set when the program stops in fake::main)"),
        "{rows:?}"
    );

    // The next session: a hidden function breakpoint on fake::main stops
    // there, x is watched again, the program goes on by itself and stops
    // when x changes.
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the value change", |f, _| {
        f.phase == Phase::Paused && f.stop_reason == "data breakpoint"
    });
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert!(
        f.data_bps
            .first()
            .is_some_and(|d| d.armed() && d.verified == Some(true)),
        "{:?}",
        f.data_bps
    );
    let console = f.console_lines(&app);
    assert!(
        console
            .iter()
            .any(|l| l.contains("Stopped to set the project's data breakpoints again"))
            && console
                .iter()
                .any(|l| l.contains("Data breakpoint on x set again")),
        "{console:?}"
    );
    let rows = with(&mut app, ide, |f, _, app| f.breakpoint_rows(app));
    assert!(
        !rows
            .iter()
            .any(|r| r.contains("fake::main") && r.starts_with("Function")),
        "the hidden breakpoint is not listed: {rows:?}"
    );
    // Deleted: the project forgets it.
    let id = app[ide].feature::<DebugFeature>().unwrap().data_bps[0].id;
    with(&mut app, ide, |f, ide, app| {
        f.delete_any_breakpoint(ide, app, id)
    });
    assert!(final_forge::debug::DebugState::load(&dir).data.is_empty());
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "the end", |f, _| f.phase == Phase::Idle);
    debug::set_client_factory(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keyboard_schemes_rebind_the_run_and_debug_keys() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let key = |app: &App, cmd: IdeCommand| app[ide].shortcut_of(cmd);
    let ext = |id: &'static str| IdeCommand::Ext(ExtCommand(id));
    let sc = |k: &str| ShortCut::parse(k).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_KEYS, "vs");
        i.feature_event(app, &IdeEvent::SettingsChanged);
    });
    assert_eq!(key(&app, ext(dbg::START)), sc("F5"));
    assert_eq!(key(&app, ext(dbg::TOGGLE_BP)), sc("F9"));
    assert_eq!(key(&app, ext(dbg::STEP_OVER)), sc("F10"));
    assert_eq!(key(&app, ext(dbg::STEP_INTO)), sc("F11"));
    assert_eq!(key(&app, IdeCommand::RunApp), sc("Ctrl+F5"));
    assert_eq!(key(&app, IdeCommand::ToggleInspector), sc("F4"));
    // No two commands share a key.
    let keys: Vec<(String, ShortCut)> = app[ide]
        .command_list()
        .iter()
        .map(|c| (c.name.clone(), app[ide].shortcut_of(c.cmd)))
        .filter(|(_, k)| k.key.is_some())
        .collect();
    let debug_keys = [
        "F5",
        "F9",
        "F10",
        "F11",
        "Ctrl+F5",
        "F4",
        "Shift+F11",
        "Ctrl+F10",
        "Shift+F5",
        "Shift+F9",
    ];
    for k in debug_keys {
        let users: Vec<&String> = keys
            .iter()
            .filter(|(_, s)| s.to_string() == k)
            .map(|(n, _)| n)
            .collect();
        assert!(users.len() <= 1, "{k} is used by {users:?}");
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_KEYS, "delphi");
        i.feature_event(app, &IdeEvent::SettingsChanged);
    });
    assert_eq!(key(&app, ext(dbg::START)), sc("F9"));
    assert_eq!(key(&app, IdeCommand::RunApp), sc("Shift+Ctrl+F9"));
    assert_eq!(key(&app, ext(dbg::TOGGLE_BP)), sc("F5"));
    assert_eq!(key(&app, IdeCommand::ToggleInspector), sc("F11"));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_KEYS, "");
        i.feature_event(app, &IdeEvent::SettingsChanged);
    });
    assert_eq!(key(&app, ext(dbg::START)), sc("Shift+F9"));
    assert_eq!(key(&app, IdeCommand::RunApp), sc("F9"));
    assert_eq!(key(&app, IdeCommand::Run), sc("Shift+Ctrl+F9"));
}

/// Debugs a real Rust program with the adapter installed here (CodeLLDB,
/// lldb-dap or GDB); ignored: it needs one installed.
#[test]
#[ignore = "external: cargo and a debug adapter"]
fn a_real_adapter_stops_at_a_breakpoint_and_shows_locals() {
    final_forge::register_languages();
    let support = final_forge::lang::rust().debug().unwrap();
    let Some(adapter) = adapter_under_test(&support.adapters()) else {
        panic!("no debug adapter installed");
    };
    let dir = project("dbgreal");
    let target = std::env::temp_dir().join("ccl_ide_debug_target");
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&dir)
        .output()
        .expect("cargo");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let exe = target
        .join("debug")
        .join(format!("dbgreal{}", std::env::consts::EXE_SUFFIX));
    let main = dir.join("src").join("main.rs");
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // A breakpoint on `println!("{x} {}", ...)` (line 4).
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3)
    });
    with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, "x"));
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &exe, &dir, final_forge::lang::rust(), None)
    });
    wait_for(
        &mut app,
        ide,
        60,
        &format!("a stop under {}", adapter.describe()),
        |f, app| {
            f.phase == Phase::Paused
                && f.locals_rows(app)
                    .iter()
                    .any(|(_, t)| t.starts_with("x = 42"))
        },
    );
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert!(
        f.frames
            .first()
            .is_some_and(|fr| fr.line == 4 && fr.name.contains("main")),
        "{:?}",
        f.frames
    );
    let locals = f.locals_rows(&app);
    // `v`'s `let` is the line before: under PDB it may not be live yet at
    // the line's first instruction (shown as not available).
    assert!(
        locals.iter().any(|(_, t)| t.starts_with("v ")),
        "{locals:?}"
    );
    wait_for(&mut app, ide, 30, "the watch", |f, app| {
        f.watch_rows(app).iter().any(|w| w.starts_with("x = 42"))
    });
    // Step over the println: its output arrives, the line moves on.
    // (A breakpoint on `println!` can have two locations: the step may
    // stop on the same line once more.)
    for _ in 0..4 {
        exec(&mut app, ide, dbg::STEP_OVER);
        wait_for(&mut app, ide, 30, "the step", |f, _| {
            f.phase == Phase::Paused && !f.frames.is_empty()
        });
        if app[ide].feature::<DebugFeature>().unwrap().frames[0].line == 5 {
            break;
        }
    }
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.frames[0].line, 5, "{:?}", f.frames);
    assert!(
        f.console_lines(&app).iter().any(|l| l == "42 3"),
        "the println's output: {:?}",
        f.console_lines(&app)
    );
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 30, "the end", |f, _| f.phase == Phase::Idle);
    let console = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .console_lines(&app);
    assert!(
        console.iter().any(|l| l.contains("exited with code 0")),
        "{console:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wave two with the real adapter (CodeLLDB on Windows): Rust values
/// pretty printed in Locals (rustc's formatters, no "Could not find LLDB
/// data formatters"), inline values, Set Next Statement, the Disassembly,
/// the Memory view, the threads and the modules.
#[test]
#[ignore = "external: cargo and a debug adapter"]
fn a_real_adapter_pretty_prints_and_shows_inline_values_threads_and_memory() {
    final_forge::register_languages();
    let support = final_forge::lang::rust().debug().unwrap();
    let Some(adapter) = adapter_under_test(&support.adapters()) else {
        panic!("no debug adapter installed");
    };
    let dir = project("dbgreal2");
    let main = dir.join("src").join("main.rs");
    std::fs::write(
        &main,
        "use std::collections::HashMap;\n\nfn main() {\n    let n = 5;\n    let v = vec![1, 2, 3];\n    let s = String::from(\"hello\");\n    let some = Some(n);\n    let mut map = HashMap::new();\n    map.insert(\"a\", 1);\n    map.insert(\"b\", 2);\n    let total = n + v.len() as i32;\n    println!(\"{total} {s} {some:?} {}\", map.len());\n    let after = total * 2;\n    println!(\"{after}\");\n}\n",
    )
    .unwrap();
    let target = std::env::temp_dir().join("ccl_ide_debug_target");
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&dir)
        .output()
        .expect("cargo");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let exe = target
        .join("debug")
        .join(format!("dbgreal2{}", std::env::consts::EXE_SUFFIX));
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(11, 4))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();
    // A breakpoint on `let after` (line 13). (On the line right after a
    // `let`, its variable is "not available" at the line's first
    // instruction under PDB: its live range starts one instruction on.)
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 12)
    });
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &exe, &dir, final_forge::lang::rust(), None)
    });
    let what = format!("a stop under {}", adapter.describe());
    wait_for(&mut app, ide, 90, &what, |f, app| {
        f.phase == Phase::Paused
            && f.locals_rows(app)
                .iter()
                .any(|(_, t)| t.starts_with("total = 8"))
    });
    let locals: Vec<String> = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .locals_rows(&app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .collect();
    eprintln!("Locals under {}: {locals:#?}", adapter.describe());
    let console = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .console_lines(&app);
    assert!(
        !console
            .iter()
            .any(|l| l.contains("Could not find LLDB data formatters")),
        "{console:?}"
    );
    if adapter.kind == debug::AdapterKind::CodeLldb {
        let row = |name: &str| {
            locals
                .iter()
                .find(|t| t.starts_with(&format!("{name} = ")))
                .cloned()
                .unwrap_or_default()
        };
        assert!(row("v").contains("size=3"), "{locals:?}");
        assert!(row("s").contains("\"hello\""), "{locals:?}");
        assert!(row("some").contains("Some(5)"), "{locals:?}");
        assert!(row("map").contains("size=2"), "{locals:?}");
    }
    // Inline values.
    let hints = with(&mut app, ide, |f, ide, app| f.inline_hints(ide, app, &main));
    eprintln!("inline values: {hints:?}");
    assert!(
        hints.iter().any(|(l, t)| *l == 3 && t.contains("n = 5")),
        "{hints:?}"
    );
    assert!(
        hints
            .iter()
            .any(|(l, t)| *l == 10 && t.contains("total = 8")),
        "{hints:?}"
    );
    // Threads and modules.
    exec(&mut app, ide, dbg::SHOW_THREADS);
    assert!(
        with(&mut app, ide, |f, _, app| f.thread_rows(app))
            .iter()
            .any(|r| r.starts_with("> "))
    );
    let caps = |app: &App, c: &str| {
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .session
            .as_ref()
            .is_some_and(|s| s.supports(c))
    };
    if caps(&app, "supportsModulesRequest") {
        wait_for(&mut app, ide, 30, "the modules", |f, app| {
            f.module_rows(app).iter().any(|r| r.contains("dbgreal2"))
        });
    }
    // The Disassembly.
    if caps(&app, "supportsDisassembleRequest") {
        exec(&mut app, ide, dbg::SHOW_DISASSEMBLY);
        wait_for(&mut app, ide, 30, "the disassembly", |f, app| {
            f.disassembly_ip_row(app).is_some()
        });
        let text = with(&mut app, ide, |f, _, app| f.disassembly_text(app)).unwrap();
        eprintln!(
            "disassembly (first rows):\n{}",
            text.lines().take(12).collect::<Vec<_>>().join("\n")
        );
        assert!(text.contains("main.rs:13"), "{text}");
    }
    // Memory: v's memory.
    if caps(&app, "supportsReadMemoryRequest") {
        with(&mut app, ide, |f, _, app| assert!(f.select_local(app, "v")));
        exec(&mut app, ide, dbg::VIEW_MEMORY);
        wait_for(&mut app, ide, 30, "the memory", |f, _| {
            !f.memory_rows().is_empty()
        });
        // v's heap buffer: its elements 1, 2, 3 (not the Vec's pointer,
        // capacity and length).
        wait_for(&mut app, ide, 30, "v's elements", |f, _| {
            f.memory_rows()
                .first()
                .is_some_and(|r| r.contains("01 00 00 00 02 00 00 00  03 00 00 00"))
        });
        eprintln!(
            "memory: {:?}",
            &app[ide].feature::<DebugFeature>().unwrap().memory_rows()[..2]
        );
        // s's: the text itself.
        with(&mut app, ide, |f, _, app| assert!(f.select_local(app, "s")));
        exec(&mut app, ide, dbg::VIEW_MEMORY);
        wait_for(&mut app, ide, 30, "s's text", |f, _| {
            f.memory_rows()
                .first()
                .is_some_and(|r| r.contains("68 65 6C 6C 6F"))
        });
    }
    // Set Next Statement back to line 11 (`let total = ...`): it runs again.
    if caps(&app, "supportsGotoTargetsRequest") {
        // The Disassembly tab is in front: back to the source.
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
                app,
                &main,
                Some(TextPos::new(10, 4))
            ))
            .unwrap()
        );
        app[editor].set_caret(TextPos::new(10, 4), false);
        exec(&mut app, ide, dbg::SET_NEXT);
        wait_for(&mut app, ide, 30, "the move", |f, _| {
            f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 11)
        });
    }
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 30, "the end", |f, _| f.phase == Phase::Idle);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Break on Panic with a real adapter: the program stops in the panic,
/// and the frame shown is the project's line that panicked.
#[test]
#[ignore = "external: cargo and a debug adapter"]
fn a_real_adapter_breaks_on_a_panic_at_the_line_that_panicked() {
    final_forge::register_languages();
    let support = final_forge::lang::rust().debug().unwrap();
    let Some(adapter) = adapter_under_test(&support.adapters()) else {
        panic!("no debug adapter installed");
    };
    let dir = project("dbgpanic");
    let target = std::env::temp_dir().join("ccl_ide_debug_target");
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&dir)
        .output()
        .expect("cargo");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // main.rs line 6 indexes past the end.
    let main = dir.join("src").join("main.rs");
    std::fs::write(&main, "fn main() {\n    let x = 42;\n    let v = vec![1, 2, 3];\n    println!(\"{x} {}\", v.len());\n    let i = v.len() + x as usize;\n    println!(\"{}\", v[i]);\n}\n").unwrap();
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&dir)
        .output()
        .expect("cargo");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let exe = target
        .join("debug")
        .join(format!("dbgpanic{}", std::env::consts::EXE_SUFFIX));
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &exe, &dir, final_forge::lang::rust(), None)
    });
    wait_for(
        &mut app,
        ide,
        60,
        &format!("the panic under {}", adapter.describe()),
        |f, _| f.phase == Phase::Paused && !f.frames.is_empty(),
    );
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.stop_reason, "panic", "{:?}", f.frames);
    let shown = &f.frames[f.frame_index];
    assert_eq!(
        (
            shown.line,
            shown
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
        ),
        (6, Some("main.rs".to_string())),
        "{:?}",
        f.frames
    );
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 30, "the end", |f, _| f.phase == Phase::Idle);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Test Explorer's Debug Test: its launch (program, arguments, folder)
/// is debugged as given; a click on a test's run glyph sets no breakpoint.
#[test]
fn test_explorer_launches_and_test_glyphs_are_left_alone() {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let dir = project("dbgtest");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // A click on a line with a test glyph runs the test (not ours).
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let marks = [("tests".to_string(), 1u64)];
        i.feature_event(
            app,
            &IdeEvent::GutterClicked {
                path: &main,
                line: 2,
                button: MouseButton::Left,
                area: features::GutterArea::Glyph,
                marks: &marks,
            },
        );
    });
    assert_eq!(with(&mut app, ide, |f, _, _| f.state.breakpoints.len()), 0);
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 1)
    });
    final_forge::lang::testing::request_debug_launch(final_forge::lang::testing::DebugLaunch {
        name: "Debug test tests::adds".into(),
        program: PathBuf::from("fake-test-binary"),
        args: vec!["tests::adds".into(), "--exact".into()],
        cwd: dir.clone(),
        language: "rust".into(),
    });
    exec(
        &mut app,
        ide,
        final_forge::lang::testing::DEBUG_LAUNCH_COMMAND,
    );
    wait_for(&mut app, ide, 5, "the test's stop", |f, _| {
        f.phase == Phase::Paused
    });
    assert!(
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .console_lines(&app)
            .iter()
            .any(|l| l == "Debug test tests::adds")
    );
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "the end", |f, _| f.phase == Phase::Idle);
    debug::set_client_factory(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lines without code (blank, comments, doc comments, attributes) take no
/// breakpoint: a click there sets it on the next line with code a few
/// lines down, else nowhere; per language comment syntax.
#[test]
fn breakpoints_skip_lines_without_code() {
    final_forge::register_languages();
    use final_forge::debug::breakpoints::{CodeRule, breakpoint_line};
    let rust = CodeRule::for_path(Path::new("a.rs")).unwrap();
    let src = [
        "//! Crate docs",           // 0
        "",                         // 1
        "/// Item docs",            // 2
        "#[derive(Debug)]",         // 3
        "struct S;",                // 4
        "/* a block",               // 5
        "   comment */",            // 6
        "fn main() {",              // 7
        "    // a comment",         // 8
        "    let s = \"//\"; /* x", // 9
        "    still comment */",     // 10
        "    let c = '\"';",        // 11
        "    /* one */ f();",       // 12
        "    #[allow(unused)]",     // 13
        "    let y = 1;",           // 14
        "}",                        // 15
    ];
    let code: Vec<usize> = rust
        .code_lines(&src)
        .iter()
        .enumerate()
        .filter(|(_, c)| **c)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(code, [4, 7, 9, 11, 12, 14, 15]);
    assert_eq!(breakpoint_line(&src, 0, Some(&rust)), Some(4));
    assert_eq!(breakpoint_line(&src, 8, Some(&rust)), Some(9));
    assert_eq!(breakpoint_line(&src, 13, Some(&rust)), Some(14));
    assert_eq!(breakpoint_line(&src, 14, Some(&rust)), Some(14));
    assert_eq!(breakpoint_line(&src, 99, Some(&rust)), None);
    // Nested block comments (Rust, Nim); too far from code: nowhere.
    assert_eq!(
        rust.code_lines(&["/* a /* b */ c", "d */ x();"]),
        [false, true]
    );
    let far = [
        "// 1", "// 2", "// 3", "// 4", "// 5", "// 6", "// 7", "x();",
    ];
    assert_eq!(breakpoint_line(&far, 0, Some(&rust)), None);
    assert_eq!(breakpoint_line(&far, 2, Some(&rust)), Some(7));
    // Nim: `#` and `#[ ... ]#`; Python and Zig line comments; C by
    // extension; an unknown file skips blank lines only.
    let nim = CodeRule::for_path(Path::new("a.nim")).unwrap();
    assert_eq!(
        nim.code_lines(&["# c", "#[ block", "]# echo 1", "## doc", "echo 2"]),
        [false, false, true, false, true]
    );
    let py = CodeRule::for_path(Path::new("a.py")).unwrap();
    assert_eq!(
        py.code_lines(&["# c", "  ", "x = 1  # c", "@dec"]),
        [false, false, true, true]
    );
    let zig = CodeRule::for_path(Path::new("a.zig")).unwrap();
    assert_eq!(
        zig.code_lines(&["/// doc", "//! top", "const x = 1;"]),
        [false, false, true]
    );
    let c = CodeRule::for_path(Path::new("a.c")).unwrap();
    assert_eq!(
        c.code_lines(&["/* a /* b */", "int x;", "#include <x.h>"]),
        [false, true, true]
    );
    assert_eq!(
        breakpoint_line(
            &["", "  ", "x"],
            0,
            CodeRule::for_path(Path::new("a.txt")).as_ref()
        ),
        Some(2)
    );

    // In the IDE: gutter clicks and F5 follow the rule.
    let (mut app, ide) = ide();
    let dir = project("dbgcode");
    let main = dir.join("src").join("main.rs");
    std::fs::write(&main, "// The program.\n\nfn main() {\n    // x is the answer\n    let x = 42;\n\n\n\n\n\n\n\n    println!(\"{x}\");\n}\n").unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    let editor = app[ide].editor_of(&main).unwrap();
    assert!(
        app[editor].gutter_hint().is_some(),
        "the faint dot under the mouse"
    );
    let click = |app: &mut App, line: usize, button: MouseButton| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            let marks: Vec<(String, u64)> = app[i.editor_of(&main).unwrap()]
                .gutter_marks_at(line)
                .iter()
                .map(|(l, m)| (l.to_string(), m.tag))
                .collect();
            i.feature_event(
                app,
                &IdeEvent::GutterClicked {
                    path: &main,
                    line,
                    button,
                    area: features::GutterArea::Glyph,
                    marks: &marks,
                },
            );
        });
    };
    let lines = |app: &mut App| {
        with(app, ide, |f, _, _| {
            f.state
                .breakpoints
                .all()
                .iter()
                .map(|b| b.line)
                .collect::<Vec<_>>()
        })
    };
    // The comment line: on the `let` below it.
    click(&mut app, 3, MouseButton::Left);
    assert_eq!(lines(&mut app), [4]);
    assert_eq!(app[editor].gutter_marks_at(4).len(), 1);
    assert!(app[editor].gutter_marks_at(3).is_empty());
    // Clicked again: the next code line has one; nothing changes.
    click(&mut app, 3, MouseButton::Left);
    assert_eq!(lines(&mut app), [4]);
    // The dot itself removes it.
    click(&mut app, 4, MouseButton::Left);
    assert!(lines(&mut app).is_empty());
    // Blank lines far from code: none.
    click(&mut app, 6, MouseButton::Left);
    assert!(lines(&mut app).is_empty());
    // The file's first comment: on `fn main() {`.
    click(&mut app, 0, MouseButton::Left);
    assert_eq!(lines(&mut app), [2]);
    // F5 on a comment line too.
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3)
    });
    assert_eq!(lines(&mut app), [2, 4]);
    let _ = std::fs::remove_dir_all(&dir);
}

mod visualizers;

#[test]
#[ignore = "set FINAL_FORGE_DEBUG_PYTHON to an absolute interpreter path with debugpy installed"]
fn python_debugpy_stops_steps_and_continues_in_the_selected_interpreter() {
    use final_forge::designer::ide::python::PythonIde;
    final_forge::register_languages();
    let interpreter = std::env::var("FINAL_FORGE_DEBUG_PYTHON").unwrap();
    let dir = std::env::temp_dir().join(format!("Final Forge debugpy {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("entry point.py");
    std::fs::write(
        &main,
        "import sys\nvalue = 41\nvalue += 1\nprint(sys.executable, value)\n",
    )
    .unwrap();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.trust_created_folder(app, &dir);
        ide.set_python_interpreter(&interpreter);
        assert!(ide.open_file(app, &main, None));
    })
    .unwrap();
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 2)
    });
    exec(&mut app, ide, dbg::START);
    wait_for(
        &mut app,
        ide,
        30,
        "debugpy breakpoint and local",
        |f, app| {
            f.phase == Phase::Paused
                && f.frames.first().is_some_and(|fr| fr.line == 3)
                && f.locals_rows(app)
                    .iter()
                    .any(|(_, row)| row.starts_with("value = 41"))
        },
    );
    exec(&mut app, ide, dbg::STEP_OVER);
    wait_for(&mut app, ide, 30, "debugpy step", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == 4)
    });
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 30, "debugpy program exit", |f, _| {
        f.phase == Phase::Idle
    });
    let console = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .console_lines(&app);
    assert!(
        console
            .iter()
            .any(|line| line.contains(&format!("{interpreter} 42"))),
        "{console:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// The debugger's reports since the last call (shown as notifications).
fn debugger_problems() -> Vec<String> {
    final_forge::workflow::take_problems()
        .into_iter()
        .filter(|(source, _)| source == "Debugger")
        .map(|(_, text)| text)
        .collect()
}

#[test]
fn a_broken_breakpoints_file_is_kept_and_reported_once() {
    let (mut app, ide) = ide();
    let dir = project("dbgbroken");
    let (file, bad) = (
        dir.join(".forge/debug.json"),
        dir.join(".forge/debug.json.bad"),
    );
    std::fs::create_dir_all(dir.join(".forge")).unwrap();
    std::fs::write(&file, "{\"breakpoints\": [").unwrap();
    let open = |app: &mut App| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    };
    assert!(open(&mut app));
    let told = debugger_problems();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("debug.json.bad"), "{told:?}");
    assert_eq!(
        std::fs::read_to_string(&bad).unwrap(),
        "{\"breakpoints\": ["
    );
    // Opened again and written over: the copy stays, and nobody is told twice.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_project(app));
    assert!(open(&mut app));
    with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, "x"));
    assert_eq!(debugger_problems(), Vec::<String>::new());
    assert!(std::fs::read_to_string(&file).unwrap().contains("watches"));
    assert_eq!(
        std::fs::read_to_string(&bad).unwrap(),
        "{\"breakpoints\": ["
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn breakpoints_that_cannot_be_saved_are_reported_once() {
    use std::os::unix::fs::PermissionsExt;
    let (mut app, ide) = ide();
    let dir = project("dbgreadonly");
    let forge = dir.join(".forge");
    std::fs::create_dir_all(&forge).unwrap();
    let mode = |m: u32| {
        std::fs::set_permissions(&forge, std::fs::Permissions::from_mode(m)).unwrap();
    };
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let mut watch = |name: &str| {
        with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, name));
        debugger_problems().len()
    };
    mode(0o555);
    assert_eq!([watch("a"), watch("b")], [1, 0], "told once while it fails");
    mode(0o755);
    assert_eq!(watch("c"), 0);
    mode(0o555);
    assert_eq!(watch("d"), 1, "a new failure is told again");
    mode(0o755);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_session_keeps_its_breakpoints_while_another_root_is_active() {
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let (a, b) = (project("dbgroota"), project("dbgrootb"));
    let main = |root: &Path| root.join("src").join("main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &a));
        assert!(i.add_root_folder(app, &b));
    });
    let open = |app: &mut App, root: &Path, line: usize| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.open_file(app, &main(root), Some(TextPos::new(line, 0)));
            assert_eq!(i.project_root(), Some(root));
        });
    };
    let rows = |app: &mut App| with(app, ide, |f, _, app| f.breakpoint_rows(app));
    open(&mut app, &b, 4);
    exec(&mut app, ide, dbg::TOGGLE_BP);
    open(&mut app, &a, 1);
    exec(&mut app, ide, dbg::TOGGLE_BP);
    assert_eq!(rows(&mut app), ["src/main.rs:2"]);
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &a,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, 5, "the stop", |f, _| {
        f.phase == Phase::Paused
    });

    // A tab of the other root: the session and its breakpoints are as before.
    open(&mut app, &b, 0);
    app.idle();
    with(&mut app, ide, |f, _, _| {
        assert_eq!(f.phase, Phase::Paused);
        assert!(f.state.breakpoints.at(&main(&a), 1).is_some());
        assert_eq!(f.state.breakpoints.len(), 1);
    });
    // The session over, the active root's are shown.
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "the end", |f, _| f.session.is_none());
    app.idle();
    with(&mut app, ide, |f, _, _| {
        assert!(f.state.breakpoints.at(&main(&b), 4).is_some());
        assert_eq!(f.state.breakpoints.len(), 1);
    });
    // Lines that moved in a text not saved yet are not lost with the root.
    let editor = app[ide].editor_of(&main(&b)).unwrap();
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(0, 0), false);
        e.insert_text(app, "\n");
    });
    open(&mut app, &a, 0);
    assert_eq!(rows(&mut app), ["src/main.rs:2"]);
    open(&mut app, &b, 0);
    assert_eq!(rows(&mut app), ["src/main.rs:6"]);
    for dir in [a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
