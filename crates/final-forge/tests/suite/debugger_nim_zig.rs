//! The debugger's newer views with real adapters on Nim and Zig programs
//! (small console programs, no CCL runtime): a breakpoint with locals,
//! inline values (a format string's arguments too), the Disassembly with
//! its arrow, an instruction breakpoint, View Memory and a write to it,
//! Set Next Statement (the caret's line, and the arrow dragged in the
//! gutter), a data breakpoint.  Each runs under every adapter the language
//! supports that is installed (`RS_DEBUG_ADAPTER` picks one); where an
//! adapter cannot do something, the IDE's message says so.  Nothing runs
//! where the toolchain is missing.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::debug::{self, AdapterKind};
use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
use final_forge::designer::ide::features::{self, GutterGlyph};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, IdeEvent};
use final_forge::lang::{self, Language};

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

fn feature(app: &App, ide: Handle<Ide>) -> &DebugFeature {
    app[ide].feature::<DebugFeature>().unwrap()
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
        if cond(feature(app, ide), app) {
            return;
        }
        if t.elapsed() > Duration::from_secs(secs) {
            let f = feature(app, ide);
            panic!(
                "timed out waiting for {what}; phase {:?}; status {:?}; frames {:?}; console {:?}",
                f.phase,
                app[ide].last_message,
                f.frames.iter().take(3).collect::<Vec<_>>(),
                f.console_lines(app)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn tool(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// The adapters to run under: `RS_DEBUG_ADAPTER`'s, else every one of
/// GDB and lldb-dap the language supports that is installed.
fn adapters(language: &dyn Language) -> Vec<AdapterKind> {
    let supported = language.debug().unwrap().adapters();
    let wanted: Vec<AdapterKind> = match std::env::var("RS_DEBUG_ADAPTER")
        .ok()
        .filter(|v| !v.is_empty())
    {
        Some(id) => AdapterKind::by_id(&id).into_iter().collect(),
        None => vec![AdapterKind::Gdb, AdapterKind::LldbDap],
    };
    wanted
        .into_iter()
        .filter(|k| supported.contains(k) && debug::adapters::find(*k, "").is_some())
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs-dbgnz-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("src")).unwrap();
    d
}

/// The program's source, where its lines are.
struct Program {
    dir: PathBuf,
    exe: PathBuf,
    src: PathBuf,
    /// 0-based: the breakpoint (a print whose format string names `count`
    /// and `total`), `total` doubled after it, `total` set before the loop.
    stop: usize,
    double: usize,
    /// The width of `count` in bytes.
    count_bytes: usize,
}

const NIM: &str = "import std/strformat

proc main() =
  var count = 3
  var total = 0
  for i in 0 ..< count:
    total += i
  echo fmt\"{count} items, {total} total\"
  total = total * 2
  echo &\"{total}\"

main()
";

const ZIG: &str = "const std = @import(\"std\");

pub fn main() void {
    var count: u32 = 3;
    var total: u32 = 0;
    _ = &count;
    var i: u32 = 0;
    while (i < count) : (i += 1) {
        total += i;
    }
    std.debug.print(\"{} items, {} total\\n\", .{ count, total });
    total = total * 2;
    std.debug.print(\"{}\\n\", .{total});
}
";

fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle} in the program"))
}

fn nim_program(nim: &Path) -> Program {
    let dir = scratch("nim");
    let src = dir.join("src").join("app.nim");
    std::fs::write(&src, NIM).unwrap();
    let exe = dir.join("app");
    // The IDE's debug build's flags (the C without optimization).
    let out = std::process::Command::new(nim)
        .arg("c")
        .args(lang::nim_debug::DEBUG_FLAGS)
        .arg("--hints:off")
        .arg(format!("--nimcache:{}", dir.join("cache").display()))
        .arg(format!("-o:{}", exe.display()))
        .arg(&src)
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Program {
        dir,
        exe,
        src,
        stop: line_of(NIM, "echo fmt"),
        double: line_of(NIM, "total = total * 2"),
        count_bytes: 8,
    }
}

/// `llvm`: built by LLVM (`-fllvm`), whose variables LLDB reads (Zig's own
/// x86-64 backend's it does not: see `lang::zig_debug`).
fn zig_program(zig: &Path, llvm: bool) -> Program {
    let dir = scratch(if llvm { "zigllvm" } else { "zig" });
    let src = dir.join("src").join("main.zig");
    std::fs::write(&src, ZIG).unwrap();
    let exe = dir.join("app");
    let out = std::process::Command::new(zig)
        .args(["build-exe", "-O", "Debug"])
        .args(llvm.then_some("-fllvm"))
        .arg(&src)
        .arg(format!("-femit-bin={}", exe.display()))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Program {
        dir,
        exe,
        src,
        stop: line_of(ZIG, "items, {} total"),
        double: line_of(ZIG, "total = total * 2"),
        count_bytes: 4,
    }
}

/// A local's row (`name = value   (type)`), by its name in the source
/// (Nim's C locals are `count_1`): the row with the source's name.
fn local(f: &DebugFeature, app: &App, name: &str) -> Option<String> {
    f.locals_rows(app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .find_map(|t| {
            let (n, rest) = t.split_once(" = ")?;
            (source_name(n) == name).then(|| format!("{name} = {rest}"))
        })
}

fn source_name(n: &str) -> &str {
    lang::nim_debug::local_name(n)
}

/// Selects the Locals row of the local the source calls `name`.
fn select(app: &mut App, ide: Handle<Ide>, name: &str) {
    // Locals reload asynchronously after every stop.
    wait_for(app, ide, 30, &format!("{name} in Locals"), |f, app| {
        f.locals_rows(app).iter().any(|(d, t)| {
            *d == 0
                && t.split_once(" = ")
                    .is_some_and(|(n, _)| source_name(n) == name)
        })
    });
    let raw = feature(app, ide)
        .locals_rows(app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .find_map(|(_, t)| {
            t.split_once(" = ")
                .map(|(n, _)| n.to_string())
                .filter(|n| source_name(n) == name)
        })
        .unwrap_or_else(|| panic!("{name} in Locals"));
    with(app, ide, |f, _, app| assert!(f.select_local(app, &raw)));
}

fn caps(app: &App, ide: Handle<Ide>, c: &str) -> bool {
    feature(app, ide)
        .session
        .as_ref()
        .is_some_and(|s| s.supports(c))
}

/// Every view under `kind` for `p`.
fn debug_views(language: &'static dyn Language, kind: AdapterKind, p: &Program) {
    let who = format!("{} under {}", language.name(), kind.name());
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_ADAPTER, kind.id())
    });
    // (A folder with only a source file: not a project; nothing needs one.)
    let _ = app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &p.dir));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &p.src,
            Some(TextPos::new(p.stop, 2))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(&p.src).unwrap();

    // A breakpoint on the print: it stops there, with count and total.
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &p.src, p.stop)
    });
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &p.exe, &p.dir, language, None)
    });
    wait_for(
        &mut app,
        ide,
        120,
        &format!("the stop ({who})"),
        |f, app| {
            f.phase == Phase::Paused
                && f.frames.first().is_some_and(|fr| fr.line == p.stop + 1)
                && local(f, app, "total").is_some()
        },
    );
    let adapter = feature(&app, ide).session.as_ref().unwrap().kind();
    assert_eq!(adapter, kind, "{who}: the adapter asked for");
    let locals: Vec<String> = feature(&app, ide)
        .locals_rows(&app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .collect();
    eprintln!("[{who}] locals: {locals:?}");
    assert!(
        local(feature(&app, ide), &app, "count").is_some_and(|r| r.starts_with("count = 3")),
        "{who}: {locals:?}"
    );
    assert!(
        local(feature(&app, ide), &app, "total").is_some_and(|r| r.starts_with("total = 3")),
        "{who}: {locals:?}"
    );
    // Locals names a Nim local as the source does (the C name is `count_1`).
    if language.id() == "nim" {
        for want in ["count", "total"] {
            assert!(
                locals.iter().any(|t| t.starts_with(&format!("{want} = "))),
                "{who}: {want} shown by its Nim name: {locals:?}"
            );
        }
        assert!(
            !locals
                .iter()
                .any(|t| t.starts_with("count_") || t.starts_with("total_")),
            "{who}: no C names in Locals: {locals:?}"
        );
    }

    // Inline values: the print names count and total in its format string.
    let hints = with(&mut app, ide, |f, ide, app| {
        f.inline_hints(ide, app, &p.src)
    });
    eprintln!("[{who}] inline values: {hints:?}");
    let at_stop = hints
        .iter()
        .find(|(l, _)| *l == p.stop)
        .map(|(_, t)| t.clone())
        .unwrap_or_default();
    assert!(
        at_stop.contains("count = 3") && at_stop.contains("total = 3"),
        "{who}: {hints:?}"
    );

    // The Disassembly, with the arrow on the program counter.
    if caps(&app, ide, "supportsDisassembleRequest") {
        exec(&mut app, ide, dbg::SHOW_DISASSEMBLY);
        wait_for(
            &mut app,
            ide,
            30,
            &format!("the disassembly ({who})"),
            |f, app| f.disassembly_ip_row(app).is_some(),
        );
        let text = with(&mut app, ide, |f, _, app| f.disassembly_text(app)).unwrap();
        let row = with(&mut app, ide, |f, _, app| f.disassembly_ip_row(app)).unwrap();
        let name = p.src.file_name().unwrap().to_string_lossy().to_string();
        eprintln!(
            "[{who}] disassembly around the arrow:\n{}",
            text.lines()
                .skip(row.saturating_sub(3))
                .take(6)
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert!(
            text.contains(&format!("{name}:{}", p.stop + 1)),
            "{who}: the source line among the instructions:\n{text}"
        );

        // An instruction breakpoint on the next instruction: Continue stops there.
        let lines: Vec<&str> = text.lines().collect();
        let next = (row + 1..lines.len())
            .find(|i| lines[*i].starts_with("  ") && !lines[*i].starts_with("    "))
            .unwrap();
        let addr = u64::from_str_radix(lines[next].split_whitespace().next().unwrap(), 16).unwrap();
        with(&mut app, ide, |f, ide, app| {
            f.toggle_instruction_breakpoint_row(ide, app, next)
        });
        if caps(&app, ide, "supportsInstructionBreakpoints") {
            wait_for(
                &mut app,
                ide,
                30,
                &format!("the instruction breakpoint ({who})"),
                |f, _| f.instr_bps.first().is_some_and(|b| b.verified.is_some()),
            );
            assert_eq!(
                feature(&app, ide).instr_bps[0].verified,
                Some(true),
                "{who}: {:?}",
                feature(&app, ide).instr_bps
            );
            exec(&mut app, ide, dbg::CONTINUE);
            wait_for(
                &mut app,
                ide,
                30,
                &format!("the instruction stop ({who})"),
                |f, _| {
                    f.phase == Phase::Paused
                        && f.frames
                            .first()
                            .and_then(|fr| fr.instruction_pointer.as_deref())
                            .and_then(debug::session::parse_address)
                            == Some(addr)
                },
            );
            eprintln!(
                "[{who}] stopped at the instruction 0x{addr:X} ({})",
                feature(&app, ide).stop_reason
            );
            assert_eq!(
                feature(&app, ide).stop_reason,
                "instruction breakpoint",
                "{who}"
            );
            with(&mut app, ide, |f, ide, app| {
                f.toggle_instruction_breakpoint(ide, app, addr, "")
            });
            assert!(feature(&app, ide).instr_bps.is_empty());
        } else {
            assert!(
                app[ide]
                    .last_message
                    .contains("has no instruction breakpoints"),
                "{who}: {}",
                app[ide].last_message
            );
            eprintln!(
                "[{who}] no instruction breakpoints: {}",
                app[ide].last_message
            );
        }
    } else {
        exec(&mut app, ide, dbg::SHOW_DISASSEMBLY);
        assert!(
            app[ide].last_message.contains("cannot disassemble"),
            "{who}: {}",
            app[ide].last_message
        );
    }

    // View Memory of count, then 7 written over it: Locals shows it.
    if caps(&app, ide, "supportsReadMemoryRequest") {
        select(&mut app, ide, "count");
        exec(&mut app, ide, dbg::VIEW_MEMORY);
        wait_for(
            &mut app,
            ide,
            30,
            &format!("count's memory ({who})"),
            |f, _| {
                f.memory_rows()
                    .first()
                    .is_some_and(|r| r.contains("  03 00 00 00"))
            },
        );
        eprintln!(
            "[{who}] memory: {:?}",
            &feature(&app, ide).memory_rows()[..1]
        );
        let at = feature(&app, ide).memory.address.unwrap();
        if caps(&app, ide, "supportsWriteMemoryRequest") {
            let mut bytes = vec![0u8; p.count_bytes];
            bytes[0] = 7;
            with(&mut app, ide, |f, ide, app| {
                f.write_memory_at(ide, app, at, &bytes)
            });
            wait_for(
                &mut app,
                ide,
                30,
                &format!("the written bytes ({who})"),
                |f, _| {
                    f.memory_rows()
                        .first()
                        .is_some_and(|r| r.contains("  07 00 00 00"))
                },
            );
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(5)
                && !local(feature(&app, ide), &app, "count")
                    .is_some_and(|r| r.starts_with("count = 7"))
            {
                app.pump(2);
                with(&mut app, ide, |f, ide, app| f.poll(ide, app));
                std::thread::sleep(Duration::from_millis(10));
            }
            let count = local(feature(&app, ide), &app, "count");
            let eval = {
                // (Nim: `count` is typed as the source writes it; the debugger knows `count_1`.)
                with(&mut app, ide, |f, ide, app| {
                    f.console_evaluate(ide, app, "count")
                });
                wait_for(&mut app, ide, 10, "the evaluation", |f, app| {
                    f.console_lines(app)
                        .iter()
                        .any(|l| l.starts_with("count") && l.contains(" = "))
                });
                feature(&app, ide)
                    .console_lines(&app)
                    .into_iter()
                    .rev()
                    .find(|l| l.starts_with("count") && l.contains(" = "))
            };
            eprintln!("[{who}] after the write: Locals {count:?}; evaluated {eval:?}");
            assert!(
                count.is_some_and(|r| r.starts_with("count = 7")),
                "{who}: Locals after the write; evaluated {eval:?}"
            );
            eprintln!(
                "[{who}] wrote 7 over count: {:?}",
                local(feature(&app, ide), &app, "count")
            );
        } else {
            eprintln!("[{who}] no writeMemory");
        }
    }

    // Set Next Statement: the caret's line (total doubled) runs next; then
    // the arrow dragged back to the print.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &p.src,
            Some(TextPos::new(p.double, 2))
        ))
        .unwrap()
    );
    let at_line = |app: &App, l: usize| {
        feature(app, ide).phase == Phase::Paused
            && feature(app, ide)
                .frames
                .first()
                .is_some_and(|fr| fr.line == l + 1)
    };
    if !at_line(&app, p.stop) {
        // (After the instruction stop: still the print's line.)
        wait_for(&mut app, ide, 10, "the print's line", |f, _| {
            f.frames.first().is_some_and(|fr| fr.line == p.stop + 1)
        });
    }
    app[editor].set_caret(TextPos::new(p.double, 2), false);
    if caps(&app, ide, "supportsGotoTargetsRequest") {
        exec(&mut app, ide, dbg::SET_NEXT);
        wait_for(
            &mut app,
            ide,
            30,
            &format!("the move to the caret ({who})"),
            |f, _| {
                f.phase == Phase::Paused
                    && f.frames.first().is_some_and(|fr| fr.line == p.double + 1)
            },
        );
        let arrow = app[editor]
            .gutter_marks_at(p.double)
            .into_iter()
            .find(|(_, m)| m.glyph == GutterGlyph::Arrow)
            .map(|(_, m)| m.clone())
            .expect("the arrow on the new line");
        assert!(arrow.draggable, "{who}: the arrow can be dragged");
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.feature_event(
                app,
                &IdeEvent::GutterDragged {
                    path: &p.src,
                    layer: dbg::LAYER,
                    tag: arrow.tag,
                    from: p.double,
                    to: p.stop,
                },
            )
        });
        wait_for(
            &mut app,
            ide,
            30,
            &format!("the arrow dragged back ({who})"),
            |f, _| {
                f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == p.stop + 1)
            },
        );
        eprintln!(
            "[{who}] Set Next Statement: to line {} by the caret, back to {} by the arrow",
            p.double + 1,
            p.stop + 1
        );
    } else {
        exec(&mut app, ide, dbg::SET_NEXT);
        assert!(
            app[ide]
                .last_message
                .contains("cannot move the next statement"),
            "{who}: {}",
            app[ide].last_message
        );
        let arrow = app[editor]
            .gutter_marks_at(p.stop)
            .into_iter()
            .find(|(_, m)| m.glyph == GutterGlyph::Arrow)
            .map(|(_, m)| m.clone())
            .expect("the arrow");
        assert!(
            !arrow.draggable,
            "{who}: no gotoTargets, so the arrow cannot be dragged"
        );
        eprintln!("[{who}] no Set Next Statement: {}", app[ide].last_message);
    }

    // A data breakpoint on total: it stops when total is doubled.
    wait_for(
        &mut app,
        ide,
        30,
        &format!("Locals again ({who})"),
        |f, app| local(f, app, "total").is_some(),
    );
    select(&mut app, ide, "total");
    exec(&mut app, ide, dbg::DATA_BP);
    if caps(&app, ide, "supportsDataBreakpoints") {
        wait_for(
            &mut app,
            ide,
            30,
            &format!("the data breakpoint ({who})"),
            |f, _| f.data_bps.first().is_some_and(|d| d.verified.is_some()),
        );
        let d = feature(&app, ide).data_bps.first().cloned();
        eprintln!(
            "[{who}] data breakpoint: {d:?}; status {}",
            app[ide].last_message
        );
        match d {
            Some(d) if d.verified == Some(true) => {
                // Continue until total changes: the print's breakpoint may
                // stop again first (its line can have two code locations).
                for _ in 0..4 {
                    let before = feature(&app, ide)
                        .frames
                        .first()
                        .map(|fr| fr.instruction_pointer.clone());
                    exec(&mut app, ide, dbg::CONTINUE);
                    wait_for(
                        &mut app,
                        ide,
                        30,
                        &format!("a stop after Continue ({who})"),
                        |f, _| {
                            f.phase == Phase::Paused
                                && f.frames.first().map(|fr| fr.instruction_pointer.clone())
                                    != before
                                && !f.frames.is_empty()
                        },
                    );
                    let f = feature(&app, ide);
                    eprintln!(
                        "[{who}] stopped ({}) at line {}",
                        f.stop_reason, f.frames[0].line
                    );
                    if f.stop_reason == "data breakpoint" || f.frames[0].line != p.stop + 1 {
                        break;
                    }
                }
                assert_eq!(
                    feature(&app, ide).stop_reason,
                    "data breakpoint",
                    "{who}: {}",
                    app[ide].last_message
                );
                eprintln!(
                    "[{who}] stopped: {} changed (line {})",
                    d.name,
                    feature(&app, ide).frames[0].line
                );
            }
            other => panic!(
                "{who}: the data breakpoint was not set: {other:?} {}",
                app[ide].last_message
            ),
        }
    } else {
        assert!(
            app[ide].last_message.contains("has no data breakpoints"),
            "{who}: {}",
            app[ide].last_message
        );
        eprintln!("[{who}] no data breakpoints: {}", app[ide].last_message);
    }

    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 30, &format!("the end ({who})"), |f, _| {
        f.phase == Phase::Idle
    });
}

#[test]
#[ignore = "external: nim or zig and a debug adapter"]
fn nim_programs_under_real_adapters_show_the_newer_views() {
    final_forge::register_languages();
    let Some(nim) = tool("nim") else {
        panic!("no nim");
    };
    let language = lang::by_id("nim").unwrap();
    let kinds = adapters(language);
    assert!(!kinds.is_empty(), "no adapter for Nim");
    let p = nim_program(&nim);
    for k in kinds {
        debug_views(language, k, &p);
    }
    let _ = std::fs::remove_dir_all(&p.dir);
}

#[test]
#[ignore = "external: nim or zig and a debug adapter"]
fn zig_programs_under_real_adapters_show_the_newer_views() {
    final_forge::register_languages();
    let Some(zig) = tool("zig") else {
        panic!("no zig");
    };
    let language = lang::by_id("zig").unwrap();
    let kinds = adapters(language);
    assert!(!kinds.is_empty(), "no adapter for Zig");
    for k in kinds {
        let p = zig_program(&zig, k != AdapterKind::Gdb);
        debug_views(language, k, &p);
        let _ = std::fs::remove_dir_all(&p.dir);
    }
}
