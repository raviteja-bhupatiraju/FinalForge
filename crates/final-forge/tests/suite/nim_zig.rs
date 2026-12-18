//! Nim and Zig applications through the IDE's own code: the New Items
//! template, a form designed (a button, an edit, a label, the button's
//! click and the edit's key-down handled) as the designer saves it and
//! keeps its unit, the language's build (the CCL runtime first), the
//! program run headless with its handler; then the language server the
//! IDE starts for the language, completing on the generated form module.
//!
//! Each test does nothing where its toolchain is not installed (Nim and
//! Zig are not on every machine); `FINAL_FORGE_RUNTIME_DIR` keeps their
//! runtime in a folder of the test run's choosing.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use ccl::reflect::Value;
use final_forge::designer::build::BuildEvent;
use final_forge::lang::{self, FormUnits, Language, ToolPaths};
use final_forge::lsp::{CharPos, LspClient, LspEvent};

/// One build of the shared runtime at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-nz-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The designer's part: Form1 with Button1 (OnClick), Edit1 (OnKeyDown)
/// and Label1, saved to `rfm`; the unit brought up to date as Save All
/// does (components, a stub per handler, the project files).
fn design(dir: &Path, rfm: &Path, units: &dyn FormUnits) -> PathBuf {
    let mut app = ccl::App::headless();
    let root = app.create_form::<ccl::forms::Form>().id();
    {
        let f = app.get_mut::<ccl::forms::Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.set_caption("Greeter");
        f.form.ctl.set_bounds(200, 120, 360, 200);
    }
    let mut add = |class: &str, name: &str, props: &[(&str, Value)]| {
        let mut c = app.classes.construct(class).unwrap();
        c.base_mut().set_name(name);
        let id = app.insert_boxed(c, Some(root));
        app.set_parent(id, Some(root));
        for (p, v) in props {
            app.get_dyn_mut(id).unwrap().set_path(p, v.clone()).unwrap();
        }
    };
    let click = units.handler_name("Button1Click");
    let key = units.handler_name("Edit1KeyDown");
    add(
        "Edit",
        "Edit1",
        &[
            ("Left", Value::Int(16)),
            ("Top", Value::Int(16)),
            ("OnKeyDown", Value::Method(Some(key))),
        ],
    );
    add(
        "Button",
        "Button1",
        &[
            ("Left", Value::Int(248)),
            ("Top", Value::Int(12)),
            ("Caption", Value::Str("Greet".into())),
            ("OnClick", Value::Method(Some(click))),
        ],
    );
    add(
        "Label",
        "Label1",
        &[
            ("Left", Value::Int(16)),
            ("Top", Value::Int(64)),
            ("Caption", Value::Str("Type a name".into())),
        ],
    );
    std::fs::write(rfm, ccl::rfm::write(&app, root)).unwrap();
    let unit = units.unit_path(rfm);
    units.ensure_project_files(dir, rfm, "Form1").unwrap();
    units
        .sync_components(
            &unit,
            "Form1",
            &final_forge::designer::form_fields(&app, root),
        )
        .unwrap();
    let handlers = final_forge::designer::form_handlers(&app, root);
    assert_eq!(handlers.len(), 2, "{handlers:?}");
    assert!(
        handlers.iter().any(|h| h.2 == "KeyArgs"),
        "typed arguments: {handlers:?}"
    );
    units.sync_handlers(&unit, "Form1", &handlers).unwrap();
    unit
}

/// Builds the project in `dir` with its language's build, as F9 does:
/// the events, and the program when it built.
fn build(
    language: &dyn Language,
    dir: &Path,
    program: &Path,
) -> (Vec<BuildEvent>, Option<PathBuf>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _job = language
        .build(
            dir,
            "debug",
            program,
            Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
        )
        .expect("a build");
    let mut events = Vec::new();
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(1500))
            .expect("the build ends");
        if let BuildEvent::Finished {
            success,
            executable,
            ..
        } = &e
        {
            let exe = executable.clone().filter(|_| *success);
            events.push(e);
            return (events, exe);
        }
        events.push(e);
    }
}

fn show(events: &[BuildEvent]) -> String {
    events
        .iter()
        .map(|e| match e {
            BuildEvent::Status(s) => s.clone(),
            BuildEvent::Message(m) => format!("MESSAGE {m}"),
            BuildEvent::Finished { success, .. } => format!("FINISHED {success}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs the program headless: its main form's button clicked by code.
fn run_selftest(exe: &Path, dir: &Path) -> String {
    let out = std::process::Command::new(exe)
        .current_dir(dir)
        .env("CCL_SELFTEST", "1")
        .env("CCL_WIDGETSET", "text")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    text
}

/// Starts `language`'s server as the IDE does, opens `file` and asks for
/// completion at `pos` until it lists items: their labels.
fn complete(
    language: &dyn Language,
    paths: &ToolPaths,
    root: &Path,
    file: &Path,
    text: &str,
    pos: CharPos,
) -> Vec<String> {
    let server = language.server().unwrap();
    let (program, args) = server.command(paths).expect("the language server is found");
    server
        .check(&program, paths)
        .unwrap_or_else(|e| panic!("{e}"));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut client =
        LspClient::start(&program, &args, root, server.settings(), Box::new(|| {})).unwrap();
    client.did_open(file, language.lsp_language_id(file), text);
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut labels = Vec::new();
    while Instant::now() < deadline && labels.is_empty() {
        // Ready first (requests before it are refused).
        while !client.is_ready() && Instant::now() < deadline {
            client.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
        let id = client.completion(file, pos, Some('.'));
        let answer = loop {
            let found = client.poll().into_iter().find_map(|e| match e {
                LspEvent::Response { id: i, result, .. } if i == id => Some(result),
                _ => None,
            });
            if let Some(r) = found {
                break r;
            }
            assert!(
                Instant::now() < deadline,
                "no answer from {}",
                server.name()
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        if let Ok(v) = answer
            && let Ok(Some(list)) = LspClient::parse::<lsp_types::request::Completion>(v)
        {
            labels = match list {
                lsp_types::CompletionResponse::Array(a) => a.into_iter().map(|i| i.label).collect(),
                lsp_types::CompletionResponse::List(l) => {
                    l.items.into_iter().map(|i| i.label).collect()
                }
            };
        }
        if labels.is_empty() {
            std::thread::sleep(Duration::from_millis(1000));
        }
    }
    client.shutdown();
    labels
}

/// Removes the project (kept with RS_NZ_KEEP, to look at or run it).
fn finish(dir: &Path) {
    if std::env::var_os("RS_NZ_KEEP").is_some() {
        eprintln!("kept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The position just after `needle` on its line in `text`.
fn after(text: &str, needle: &str) -> CharPos {
    let (i, line) = text
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle} in\n{text}"));
    CharPos::new(
        i as u32,
        (line[..line.find(needle).unwrap()].chars().count() + needle.chars().count()) as u32,
    )
}

#[test]
#[ignore = "external: nim+nimble"]
fn a_nim_application_is_designed_built_and_run() {
    final_forge::register_languages();
    let nim = lang::by_id("nim").unwrap();
    let nimble = nim
        .toolchain()
        .unwrap()
        .locate("")
        .expect("nimble is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("nim");
    // New Items > Nim: Application.
    let template = nim
        .templates()
        .iter()
        .find(|t| t.form)
        .expect("a Nim application template");
    let rfm = nim.create_from_template(template.key, &dir).unwrap();
    assert!(lang::form_project(&rfm).is_some_and(|(d, l)| d == dir && l.id() == "nim"));
    let units = lang::form_units_for(&rfm);
    let unit = design(&dir, &rfm, units);
    // The code you write in the handlers.
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen("sender: Button) =\n  ## Handles `OnClick`.\n  discard", "sender: Button) =\n  ## Handles `OnClick`.\n  self.Label1.caption = \"Hello, \" & self.Edit1.text\n  echo \"clicked\"", 1);
    let text = text.replacen("args: KeyArgs) =\n  ## Handles `OnKeyDown`.\n  discard", "args: KeyArgs) =\n  ## Handles `OnKeyDown`.\n  if args.key == 13:\n    self.Button1.click()", 1);
    assert!(
        text.contains("echo \"clicked\"") && text.contains("args.key == 13"),
        "{text}"
    );
    std::fs::write(&unit, &text).unwrap();
    // A selftest in place of the message loop.
    let main = units.main_file(&dir).unwrap();
    let m = std::fs::read_to_string(&main).unwrap().replace(
        "app.run()\n",
        "import std/os\nif getEnv(\"CCL_SELFTEST\") != \"\":\n  let f = app.mainForm\n  f.find(\"Edit1\")[\"Text\"] = \"Nim\"\n  f.find(\"Button1\").click()\n  echo \"selftest: \", f.find(\"Label1\")[\"Caption\"]\nelse:\n  app.run()\n",
    );
    std::fs::write(&main, m).unwrap();

    let (events, exe) = build(nim, &dir, &nimble);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    assert!(
        !log.contains("is not handled"),
        "every handler is bound:\n{log}"
    );
    let out = run_selftest(&exe, &dir);
    assert!(
        out.contains("clicked") && out.contains("selftest: Hello, Nim"),
        "{out}"
    );

    // nimlangserver completes the form's components (unit1_form.nim).
    // Without it the IDE gives syntax only (it says so), and so does
    // this test.
    if nim
        .server()
        .unwrap()
        .command(&ToolPaths::default())
        .is_none()
    {
        eprintln!("nimlangserver is not installed: completion skipped");
        finish(&dir);
        return;
    }
    // As you type `self.` on a line of its own.
    let text = std::fs::read_to_string(&unit).unwrap().replacen(
        "  echo \"clicked\"",
        "  echo \"clicked\"\n  self.",
        1,
    );
    let pos = after(&text, "\n  self.\n".trim_matches('\n'));
    let pos = CharPos::new(
        text.lines().position(|l| l == "  self.").unwrap() as u32,
        pos.col,
    );
    let labels = complete(nim, &ToolPaths::default(), &dir, &unit, &text, pos);
    for want in ["Button1", "Edit1", "Label1"] {
        assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
    }
    finish(&dir);
}

#[test]
#[ignore = "external: zig"]
fn a_zig_application_is_designed_built_and_run() {
    final_forge::register_languages();
    let zig = lang::by_id("zig").unwrap();
    let zig_exe = zig
        .toolchain()
        .unwrap()
        .locate("")
        .expect("zig is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("zig");
    let template = zig
        .templates()
        .iter()
        .find(|t| t.form)
        .expect("a Zig application template");
    let rfm = zig.create_from_template(template.key, &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let unit = design(&dir, &rfm, units);
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen(
        "sender: cls.Button) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n",
        "sender: cls.Button) !void {\n        _ = self;\n        _ = sender;\n        var buf: [128]u8 = undefined;\n        const name = try std.fmt.bufPrint(&buf, \"Hello, {s}\", .{try form.Edit1().text()});\n        try form.Label1().setCaption(name);\n        std.debug.print(\"clicked\\n\", .{});\n",
        1,
    );
    let text = text.replacen(
        "args: cls.KeyArgs) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n        _ = args;\n",
        "args: cls.KeyArgs) !void {\n        _ = self;\n        _ = sender;\n        if (try args.key() == 13) try form.Button1().component().click();\n",
        1,
    );
    assert!(
        text.contains("clicked") && text.contains("args.key() == 13"),
        "{text}"
    );
    std::fs::write(&unit, &text).unwrap();
    let main = units.main_file(&dir).unwrap();
    let m = std::fs::read_to_string(&main).unwrap().replace(
        "    try app.run();\n",
        "    if (std.c.getenv(\"CCL_SELFTEST\") != null) {\n        const f = ccl.Component{ .raw = app.raw, .id = ccl.c.ccl_main_form(app.raw) };\n        try f.find(\"Edit1\").setStr(\"Text\", \"Zig\");\n        try f.find(\"Button1\").click();\n        std.debug.print(\"selftest: {s}\\n\", .{try f.find(\"Label1\").getStr(\"Caption\")});\n        return;\n    }\n    try app.run();\n",
    );
    std::fs::write(&main, m).unwrap();

    let (events, exe) = build(zig, &dir, &zig_exe);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    let out = run_selftest(&exe, &dir);
    assert!(
        out.contains("clicked") && out.contains("selftest: Hello, Zig"),
        "{out}"
    );

    // zls of Zig's version (another one is refused) completes the form's
    // components (unit1_form.zig).
    let zls = zig.server().unwrap();
    let zig_version = zig
        .toolchain()
        .unwrap()
        .version(&zig_exe)
        .unwrap_or_default();
    for other in [Path::new("/usr/bin/zls"), Path::new("/usr/sbin/zls")] {
        if other.is_file()
            && lang::program_version(other, &["--version"])
                .is_some_and(|v| !lang::zig::versions_match(&v, &zig_version))
        {
            assert!(
                zls.check(other, &ToolPaths::default()).is_err(),
                "{} is not zig {zig_version}'s",
                other.display()
            );
        }
    }
    // Completion needs a zls of the installed zig's version (zig and zls
    // are released together); the IDE says so, and so does this test.
    if let Err(e) = zls
        .command(&ToolPaths::default())
        .ok_or_else(|| "no zls".to_string())
        .and_then(|(program, _)| zls.check(&program, &ToolPaths::default()))
    {
        eprintln!("zls completion skipped: {e}");
        finish(&dir);
        return;
    }
    let text = std::fs::read_to_string(&unit).unwrap();
    let pos = after(&text, "try form.");
    let labels = complete(zig, &ToolPaths::default(), &dir, &unit, &text, pos);
    for want in ["Button1", "Edit1", "Label1"] {
        assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
    }
    finish(&dir);
}

// ---- parity with Rust: inherited forms, background work, the debugger,
// ---- tests, compile errors, packages ---------------------------------------

/// A Nim project from the Application template, designed as the first
/// test designs it, with handler code: `(dir, rfm, unit)`.
fn nim_designed(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let nim = lang::by_id("nim").unwrap();
    let dir = scratch(name);
    let template = nim.templates().iter().find(|t| t.form).unwrap();
    let rfm = nim.create_from_template(template.key, &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let unit = design(&dir, &rfm, units);
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen("sender: Button) =\n  ## Handles `OnClick`.\n  discard", "sender: Button) =\n  ## Handles `OnClick`.\n  self.Label1.caption = \"Hello, \" & self.Edit1.text\n  echo \"clicked\"", 1);
    std::fs::write(&unit, &text).unwrap();
    (dir, rfm, unit)
}

/// A Zig project from the Application template, designed, with handler
/// code: `(dir, rfm, unit)`.
fn zig_designed(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let zig = lang::by_id("zig").unwrap();
    let dir = scratch(name);
    let template = zig.templates().iter().find(|t| t.form).unwrap();
    let rfm = zig.create_from_template(template.key, &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let unit = design(&dir, &rfm, units);
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen(
        "sender: cls.Button) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n",
        "sender: cls.Button) !void {\n        _ = self;\n        _ = sender;\n        var buf: [128]u8 = undefined;\n        const name = try std.fmt.bufPrint(&buf, \"Hello, {s}\", .{try form.Edit1().text()});\n        try form.Label1().setCaption(name);\n        std.debug.print(\"clicked\\n\", .{});\n",
        1,
    );
    std::fs::write(&unit, &text).unwrap();
    (dir, rfm, unit)
}

/// File > New Items > Frame: Frame1 with a Button1 (its own handler,
/// named as the form's Button1's is) and a Label1.  Returns the frame's unit.
fn add_frame(dir: &Path) -> PathBuf {
    let rfm = final_forge::designer::wizards::add_unit_to_project(
        dir,
        final_forge::designer::wizards::Wizard::Frame,
    )
    .unwrap();
    assert!(rfm.ends_with("frame1.rfm"), "{}", rfm.display());
    let units = lang::form_units_for(&rfm);
    let click = units.handler_name("Button1Click");
    std::fs::write(&rfm, format!("object Frame1: Frame\n  Width = 200\n  Height = 60\n  object Button1: Button\n    Caption = 'In frame'\n    OnClick = {click}\n  end\n  object Label1: Label\n    Top = 30\n    Caption = 'frame label'\n  end\nend\n")).unwrap();
    let unit = units.unit_path(&rfm);
    units.sync_components(&unit, "Frame1", &[]).unwrap();
    units
        .add_handler(&unit, "Frame1", &click, "OnClick", "()", "Button")
        .unwrap();
    unit
}

/// File > New Items > Inherited Form on `rfm`, then the descendant
/// designed: it changes Button1's caption and adds CheckBox1 with its own
/// handler, and holds the project's frame (Frame11).  Returns the
/// descendant's unit.
fn inherit_form(dir: &Path, rfm: &Path) -> PathBuf {
    let rfm2 = final_forge::designer::inherit::add_inherited_form(dir, rfm).unwrap();
    assert!(rfm2.ends_with("unit2.rfm"), "{}", rfm2.display());
    let units = lang::form_units_for(&rfm2);
    let check = units.handler_name("CheckBox1Click");
    std::fs::write(&rfm2, format!("inherited Form2: Form1\n  Caption = 'Heir'\n  inherited Button1: Button\n    Caption = 'Greet 2'\n  end\n  object CheckBox1: CheckBox\n    Left = 16\n    Top = 100\n    OnClick = {check}\n  end\n  object Frame11: Frame1\n    Left = 8\n    Top = 130\n  end\nend\n")).unwrap();
    let unit2 = units.unit_path(&rfm2);
    units.sync_components(&unit2, "Form2", &[]).unwrap();
    units
        .add_handler(&unit2, "Form2", &check, "OnClick", "()", "CheckBox")
        .unwrap();
    unit2
}

#[test]
#[ignore = "external: nim+nimble"]
fn a_nim_inherited_form_and_background_work() {
    final_forge::register_languages();
    let nim = lang::by_id("nim").unwrap();
    let nimble = nim
        .toolchain()
        .unwrap()
        .locate("")
        .expect("nimble is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, rfm, _unit) = nim_designed("niminherit");
    let frame = add_frame(&dir);
    let text = std::fs::read_to_string(&frame).unwrap().replacen("  ## Handles `OnClick`.\n  discard", "  ## Handles `OnClick`.\n  self.Label1.caption = \"frame clicked\"\n  echo \"frame handler\"", 1);
    assert!(
        text.contains("proc button1Click(self: Frame1; sender: Button) =")
            && text.contains("frame handler"),
        "{text}"
    );
    std::fs::write(&frame, text).unwrap();
    let fmodule = std::fs::read_to_string(lang::nim::form_module_path(&frame)).unwrap();
    assert!(
        fmodule.contains("type Frame1* = object of Component")
            && fmodule.contains("cclFrameProc(Frame1, frame1Rfm, frame1Rfm, \"frame1.nim\")"),
        "{fmodule}"
    );
    let unit2 = inherit_form(&dir, &rfm);
    let module = std::fs::read_to_string(lang::nim::form_module_path(&unit2)).unwrap();
    assert!(
        module.contains("type Form2* = object of Form1")
            && module.contains("import unit1")
            && module.contains("const unit2Chain* = [staticRead(\"unit1.rfm\"), unit2Rfm]"),
        "{module}"
    );
    assert!(
        module.contains("proc CheckBox1*(self: Form2): CheckBox")
            && !module.contains("proc Button1*"),
        "only its own components: {module}"
    );
    assert!(module.contains("import frame1") && module.contains("proc Frame11*(self: Form2): Frame1 = Frame1(raw: self.raw, id: self.find(\"Frame11\").id)"), "the frame it holds, typed: {module}");
    // Its own handler.
    let text = std::fs::read_to_string(&unit2).unwrap().replacen(
        "  ## Handles `OnClick`.\n  discard",
        "  ## Handles `OnClick`.\n  echo \"own handler: \", self.caption",
        1,
    );
    std::fs::write(&unit2, text).unwrap();
    let units = lang::form_units_for(&rfm);
    let main = units.main_file(&dir).unwrap();
    let m = std::fs::read_to_string(&main).unwrap();
    assert!(
        m.contains("import unit2") && m.contains("discard unit2.Form2.create(app)"),
        "{m}"
    );
    let m = m.replace("discard unit2.Form2.create(app)", "let form2 = unit2.Form2.create(app)").replace(
        "app.run()\n",
        "import std/os\n\
         var finished = false\n\
         if getEnv(\"CCL_SELFTEST\") != \"\":\n\
         \x20 form2.Edit1.text = \"Heir\"\n\
         \x20 form2.Button1.click()\n\
         \x20 echo \"selftest2: \", form2.Label1.caption, \" / \", form2.Button1.caption\n\
         \x20 form2.CheckBox1.click()\n\
         \x20 form2.Frame11.Button1.click()\n\
         \x20 echo \"frame: \", form2.Frame11.Label1.caption, \" / \", form2.Label1.caption\n\
         \x20 var p = newProgress(app, proc (v: int; t: string) = echo \"progress \", v, \" \", t)\n\
         \x20 runInBackground(app, proc () {.gcsafe.} =\n\
         \x20   for i in 1 .. 3: p.report(i, \"step\")\n\
         \x20 , proc () = finished = true)\n\
         \x20 while not finished:\n\
         \x20   app.processMessages()\n\
         \x20   sleep(5)\n\
         \x20 p.free()\n\
         \x20 form2.setTaskbarProgress(tsNormal, 1, 2)\n\
         \x20 echo \"background done\"\n\
         else:\n\
         \x20 app.run()\n",
    );
    std::fs::write(&main, m).unwrap();
    let (events, exe) = build(nim, &dir, &nimble);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    assert!(
        !log.contains("is not handled"),
        "every handler is bound (the inherited ones too):\n{log}"
    );
    let out = run_selftest(&exe, &dir);
    assert!(
        out.contains("clicked") && out.contains("selftest2: Hello, Heir / Greet 2"),
        "the ancestor's handler on the descendant: {out}"
    );
    assert!(out.contains("own handler: Heir"), "{out}");
    assert!(
        out.contains("frame handler") && out.contains("frame: frame clicked / Hello, Heir"),
        "the frame's own handler, on its instance: {out}"
    );
    assert!(
        out.contains("progress 3 step") && out.contains("background done"),
        "{out}"
    );
    finish(&dir);
}

#[test]
#[ignore = "external: zig"]
fn a_zig_inherited_form_and_background_work() {
    final_forge::register_languages();
    let zig = lang::by_id("zig").unwrap();
    let zig_exe = zig
        .toolchain()
        .unwrap()
        .locate("")
        .expect("zig is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, rfm, _unit) = zig_designed("ziginherit");
    let frame = add_frame(&dir);
    let text = std::fs::read_to_string(&frame).unwrap();
    let text = text.replacen("sender: cls.Button) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n", "sender: cls.Button) !void {\n        _ = self;\n        _ = sender;\n        try form.Label1().setCaption(\"frame clicked\");\n        std.debug.print(\"frame handler\\n\", .{});\n", 1);
    assert!(
        text.contains("form: Frame1, sender: cls.Button") && text.contains("frame handler"),
        "{text}"
    );
    std::fs::write(&frame, text).unwrap();
    let fmodule = std::fs::read_to_string(lang::zig::form_module_path(&frame)).unwrap();
    assert!(
        fmodule.contains("try app.registerFrame(\"Frame1\", rfm);")
            && fmodule.contains("ccl_frame_of"),
        "{fmodule}"
    );
    let unit2 = inherit_form(&dir, &rfm);
    let module = std::fs::read_to_string(lang::zig::form_module_path(&unit2)).unwrap();
    assert!(
        module.contains("const Ancestor = @import(\"unit1_form.zig\").Form1;")
            && module.contains("@embedFile(\"unit1.rfm\"), @embedFile(\"unit2.rfm\")"),
        "{module}"
    );
    assert!(
        module.contains("pub fn Button1(self: Form2)")
            && module.contains("pub fn CheckBox1(self: Form2)"),
        "the chain's components: {module}"
    );
    assert!(
        module.contains("pub fn Frame11(self: Form2) @import(\"frame1_form.zig\").Frame1 {"),
        "the frame it holds, typed: {module}"
    );
    let text = std::fs::read_to_string(&unit2).unwrap();
    assert!(
        text.contains("ancestor: @import(\"unit1.zig\").Handlers = .{},"),
        "{text}"
    );
    let text = text.replacen("sender: cls.CheckBox) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n", "sender: cls.CheckBox) !void {\n        _ = self;\n        _ = sender;\n        std.debug.print(\"own handler: {s}\\n\", .{try form.base.getStr(\"Caption\")});\n", 1);
    assert!(text.contains("own handler"), "{text}");
    std::fs::write(&unit2, text).unwrap();
    let units = lang::form_units_for(&rfm);
    let main = units.main_file(&dir).unwrap();
    let m = std::fs::read_to_string(&main).unwrap();
    assert!(
        m.contains("_ = try unit2.Form2.create(&app, &unit2_handlers);"),
        "{m}"
    );
    let m = m.replace("_ = try unit2.Form2.create(&app, &unit2_handlers);", "const form2 = try unit2.Form2.create(&app, &unit2_handlers);").replace(
        "    try app.run();\n",
        "    if (std.c.getenv(\"CCL_SELFTEST\") != null) {\n\
         \x20       try form2.Edit1().component().setStr(\"Text\", \"Heir\");\n\
         \x20       try form2.Button1().component().click();\n\
         \x20       std.debug.print(\"selftest2: {s}\", .{try form2.Label1().component().getStr(\"Caption\")});\n\
         \x20       std.debug.print(\" / {s}\\n\", .{try form2.Button1().component().getStr(\"Caption\")});\n\
         \x20       try form2.CheckBox1().component().click();\n\
         \x20       try form2.Frame11().Button1().component().click();\n\
         \x20       std.debug.print(\"frame: {s}\", .{try form2.Frame11().Label1().component().getStr(\"Caption\")});\n\
         \x20       std.debug.print(\" / {s}\\n\", .{try form2.Label1().component().getStr(\"Caption\")});\n\
         \x20       const Bg = struct {\n\
         \x20           progress: ccl.Progress = undefined,\n\
         \x20           done: bool = false,\n\
         \x20           fn onProgress(self: *@This(), v: i64, t: []const u8) void {\n\
         \x20               _ = self;\n\
         \x20               std.debug.print(\"progress {d} {s}\\n\", .{ v, t });\n\
         \x20           }\n\
         \x20           fn work(self: *@This()) void {\n\
         \x20               var i: i64 = 1;\n\
         \x20               while (i <= 3) : (i += 1) self.progress.report(i, \"step\");\n\
         \x20           }\n\
         \x20           fn finish(self: *@This()) void {\n\
         \x20               self.done = true;\n\
         \x20           }\n\
         \x20       };\n\
         \x20       var bg = Bg{};\n\
         \x20       bg.progress = try ccl.Progress.init(&app, &bg, Bg.onProgress);\n\
         \x20       defer bg.progress.deinit();\n\
         \x20       try ccl.runInBackground(&app, &bg, Bg.work, Bg.finish);\n\
         \x20       while (!@atomicLoad(bool, &bg.done, .acquire)) try app.processMessages();\n\
         \x20       try ccl.setTaskbarProgress(form2.base, .normal, 1, 2);\n\
         \x20       std.debug.print(\"background done\\n\", .{});\n\
         \x20       return;\n\
         \x20   }\n\
         \x20   try app.run();\n",
    );
    std::fs::write(&main, m).unwrap();
    let (events, exe) = build(zig, &dir, &zig_exe);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    let out = run_selftest(&exe, &dir);
    assert!(
        out.contains("clicked") && out.contains("selftest2: Hello, Heir / Greet 2"),
        "the ancestor's handler on the descendant: {out}"
    );
    assert!(out.contains("own handler: Heir"), "{out}");
    assert!(
        out.contains("frame handler") && out.contains("frame: frame clicked / Hello, Heir"),
        "the frame's own handler, on its instance: {out}"
    );
    assert!(
        out.contains("progress 3 step") && out.contains("background done"),
        "{out}"
    );
    finish(&dir);
}

// ---- the debugger --------------------------------------------------------------

mod debugging {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use ccl::prelude::*;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::features;
    use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
    use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
    use final_forge::lang::Language;

    fn with<R>(
        app: &mut App,
        ide: Handle<Ide>,
        f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App) -> R,
    ) -> R {
        features::with_feature::<DebugFeature, _>(app, ide.id(), f)
            .expect("the debug feature is installed")
    }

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
                    "timed out waiting for {what}; phase {:?}; frames {:?}; console {:?}",
                    f.phase,
                    f.frames,
                    f.console_lines(app)
                );
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Debugs `exe` (the project in `dir`, of `language`) headless, with a
    /// breakpoint on the 0-based `line` of `file`: it stops there, shows
    /// the frame, continues to the end.  Skipped (false) without an adapter.
    pub fn stops_at(
        language: &'static dyn Language,
        dir: &Path,
        exe: &Path,
        file: &Path,
        line: usize,
    ) -> bool {
        let support = language.debug().unwrap();
        let Some(adapter) =
            final_forge::debug::adapters::find_first(&support.adapters(), None, &|_| String::new())
        else {
            panic!("no debug adapter for {}", language.name());
        };
        // The program clicks its button itself, headless.
        unsafe {
            std::env::set_var("CCL_SELFTEST", "1");
            std::env::set_var("CCL_WIDGETSET", "text");
        }
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = final_forge::open_ide(&mut app, None);
        app.show_form(ide);
        app.sync();
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
                .unwrap()
        );
        with(&mut app, ide, |f, ide, app| {
            f.toggle_breakpoint(ide, app, file, line)
        });
        with(&mut app, ide, |f, ide, app| {
            f.launch_program(ide, app, exe, dir, language, None)
        });
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        wait_for(
            &mut app,
            ide,
            120,
            &format!("a stop in {name} under {}", adapter.describe()),
            |f, _| {
                f.phase == Phase::Paused
                    && f.frames
                        .first()
                        .is_some_and(|fr| fr.path.as_ref().is_some_and(|p| p.ends_with(&name)))
            },
        );
        let f = app[ide].feature::<DebugFeature>().unwrap();
        assert_eq!(f.frames[0].line, line + 1, "{:?}", f.frames);
        assert!(
            f.frames[0].name.ends_with("button1Click"),
            "the handler, by its name in the language: {:?}",
            f.frames
        );
        eprintln!(
            "{} stopped at {name}:{} in {} (frames {:?})",
            adapter.describe(),
            line + 1,
            f.frames[0].name,
            f.frames
                .iter()
                .take(3)
                .map(|fr| fr.name.clone())
                .collect::<Vec<_>>()
        );
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(dbg::CONTINUE)))
        });
        wait_for(&mut app, ide, 60, "the end", |f, _| f.phase == Phase::Idle);
        unsafe {
            std::env::remove_var("CCL_SELFTEST");
            std::env::remove_var("CCL_WIDGETSET");
        }
        true
    }
}

#[test]
#[ignore = "external: nim+nimble+zig and debug adapters"]
fn nim_and_zig_programs_stop_at_a_breakpoint() {
    final_forge::register_languages();
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let nim = lang::by_id("nim").unwrap();
    {
        let nimble = nim
            .toolchain()
            .unwrap()
            .locate("")
            .expect("nimble is installed");
        let (dir, _rfm, unit) = nim_designed("nimdebug");
        let main = lang::form_units_for(&_rfm).main_file(&dir).unwrap();
        let m = std::fs::read_to_string(&main).unwrap().replace("app.run()\n", "import std/os\nif getEnv(\"CCL_SELFTEST\") != \"\":\n  app.mainForm.find(\"Button1\").click()\nelse:\n  app.run()\n");
        std::fs::write(&main, m).unwrap();
        // The debugger's build: the form project's runtime, then nimble
        // build --debugger:native.
        let support = nim.debug().unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let job = support.debug_build(
            &dir,
            &nimble,
            Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
        );
        assert!(job.is_ok(), "a Nim form project has a debug build");
        let mut events = Vec::new();
        let exe = loop {
            let e = rx
                .recv_timeout(Duration::from_secs(1500))
                .expect("the build ends");
            if let BuildEvent::Finished {
                success,
                executable,
                ..
            } = &e
            {
                let exe = executable.clone().filter(|_| *success);
                events.push(e);
                break exe;
            }
            events.push(e);
        };
        let exe = exe.unwrap_or_else(|| panic!("the debug build failed:\n{}", show(&events)));
        let text = std::fs::read_to_string(&unit).unwrap();
        let line = text
            .lines()
            .position(|l| l.contains("self.Label1.caption = "))
            .unwrap();
        debugging::stops_at(nim, &dir, &exe, &unit, line);
        finish(&dir);
    }
    let zig = lang::by_id("zig").unwrap();
    {
        let zig_exe = zig
            .toolchain()
            .unwrap()
            .locate("")
            .expect("zig is installed");
        let (dir, rfm, unit) = zig_designed("zigdebug");
        let main = lang::form_units_for(&rfm).main_file(&dir).unwrap();
        let m = std::fs::read_to_string(&main).unwrap().replace(
            "    try app.run();\n",
            "    if (std.c.getenv(\"CCL_SELFTEST\") != null) {\n        const f = ccl.Component{ .raw = app.raw, .id = ccl.c.ccl_main_form(app.raw) };\n        try f.find(\"Button1\").click();\n        return;\n    }\n    try app.run();\n",
        );
        std::fs::write(&main, m).unwrap();
        let (events, exe) = build(zig, &dir, &zig_exe);
        let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{}", show(&events)));
        let text = std::fs::read_to_string(&unit).unwrap();
        let line = text
            .lines()
            .position(|l| l.contains("try form.Label1().setCaption(name);"))
            .unwrap();
        debugging::stops_at(zig, &dir, &exe, &unit, line);
        finish(&dir);
    }
}

// ---- the Test Explorer's support, compile errors in Problems -----------------------

/// Runs `language`'s tests of the project in `root` as the Test Explorer
/// does: the items found, and each one's final status.
fn run_tests(
    language: &dyn Language,
    root: &Path,
    tool: &Path,
) -> (Vec<String>, Vec<(String, String)>) {
    let support = language.tests().expect("test support");
    let items = support.scan(root);
    let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    let mut results = Vec::new();
    for c in support.run_commands(root, tool, None) {
        let (out, code) = final_forge::testing::runner::output(&c);
        let mut parser = support.parser(root, &items);
        let mut events = Vec::new();
        for l in out.lines() {
            events.extend(parser.line(l));
        }
        events.extend(parser.finish(code));
        for e in events {
            match e {
                lang::testing::TestEvent::Finished(id, r) => {
                    results.push((id, r.status.label().to_string()))
                }
                lang::testing::TestEvent::Discovered(item, r) => {
                    results.push((item.id, r.status.label().to_string()))
                }
                _ => {}
            }
        }
        if results.is_empty() {
            eprintln!("{}:\n{out}", c.display());
        }
    }
    (ids, results)
}

fn status_of<'a>(results: &'a [(String, String)], id_part: &str) -> Option<&'a str> {
    results
        .iter()
        .rev()
        .find(|(id, _)| id.contains(id_part))
        .map(|(_, s)| s.as_str())
}

#[test]
#[ignore = "external: nim+nimble+zig"]
fn nim_and_zig_tests_run_and_compile_errors_have_locations() {
    final_forge::register_languages();
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let nim = lang::by_id("nim").unwrap();
    {
        let nimble = nim
            .toolchain()
            .unwrap()
            .locate("")
            .expect("nimble is installed");
        let dir = scratch("nimtests");
        let main = nim.create_from_template("nim_console", &dir).unwrap();
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("tests").join("test1.nim"), "import unittest\n\nsuite \"math\":\n  test \"adds\":\n    check 1 + 1 == 2\n  test \"fails\":\n    check 1 + 1 == 3\n").unwrap();
        let (ids, results) = run_tests(nim, &dir, &nimble);
        assert!(
            ids.iter().any(|i| i.contains("adds")) && ids.iter().any(|i| i.contains("fails")),
            "{ids:?}"
        );
        assert_eq!(status_of(&results, "adds"), Some("passed"), "{results:?}");
        assert_eq!(status_of(&results, "fails"), Some("failed"), "{results:?}");
        // A compile error: its file and line.
        let text = std::fs::read_to_string(&main).unwrap();
        std::fs::write(
            &main,
            text.replace("echo greeting(name)", "echo greeting(undefinedThing)"),
        )
        .unwrap();
        let (events, exe) = build(nim, &dir, &nimble);
        assert!(exe.is_none());
        let err = events.iter().find_map(|e| match e {
            BuildEvent::Message(m) if m.is_error() => Some(m.clone()),
            _ => None,
        });
        let err = err.unwrap_or_else(|| panic!("an error message:\n{}", show(&events)));
        let line = std::fs::read_to_string(&main)
            .unwrap()
            .lines()
            .position(|l| l.contains("undefinedThing"))
            .unwrap()
            + 1;
        assert_eq!(
            (
                err.file
                    .as_deref()
                    .and_then(|f| f.file_name())
                    .map(|f| f.to_string_lossy().to_string()),
                err.line
            ),
            (
                main.file_name().map(|f| f.to_string_lossy().to_string()),
                line
            ),
            "{err:?}"
        );
        assert!(
            err.column > 0 && err.text.contains("undefinedThing"),
            "{err:?}"
        );
        finish(&dir);
    }
    let zig = lang::by_id("zig").unwrap();
    {
        let zig_exe = zig
            .toolchain()
            .unwrap()
            .locate("")
            .expect("zig is installed");
        let dir = scratch("zigtests");
        let main = zig.create_from_template("zig_console", &dir).unwrap();
        let text = std::fs::read_to_string(&main).unwrap();
        std::fs::write(&main, format!("{text}\ntest \"adds\" {{\n    try std.testing.expect(1 + 1 == 2);\n}}\n\ntest \"fails\" {{\n    try std.testing.expect(1 + 1 == 3);\n}}\n")).unwrap();
        let (ids, results) = run_tests(zig, &dir, &zig_exe);
        assert!(
            ids.iter().any(|i| i.contains("adds")) && ids.iter().any(|i| i.contains("fails")),
            "{ids:?}"
        );
        assert_eq!(status_of(&results, "adds"), Some("passed"), "{results:?}");
        assert_eq!(status_of(&results, "fails"), Some("failed"), "{results:?}");
        let text = std::fs::read_to_string(&main).unwrap();
        std::fs::write(
            &main,
            text.replacen("std.debug.print(", "std.debug.print(undefined_thing, ", 1),
        )
        .unwrap();
        let (events, exe) = build(zig, &dir, &zig_exe);
        assert!(exe.is_none());
        let err = events.iter().find_map(|e| match e {
            BuildEvent::Message(m) if m.is_error() => Some(m.clone()),
            _ => None,
        });
        let err = err.unwrap_or_else(|| panic!("an error message:\n{}", show(&events)));
        let line = std::fs::read_to_string(&main)
            .unwrap()
            .lines()
            .position(|l| l.contains("undefined_thing"))
            .unwrap()
            + 1;
        assert_eq!(
            (
                err.file
                    .as_deref()
                    .and_then(|f| f.file_name())
                    .map(|f| f.to_string_lossy().to_string()),
                err.line
            ),
            (Some("main.zig".to_string()), line),
            "{err:?}"
        );
        assert!(
            err.column > 0 && err.text.contains("undefined_thing"),
            "{err:?}"
        );
        finish(&dir);
    }
}

// ---- component packages: typed classes in the runtime's bindings ---------------------

#[test]
#[ignore = "external: nimble"]
fn a_runtime_with_a_package_has_typed_classes_for_it() {
    final_forge::register_languages();
    let nim = lang::by_id("nim").unwrap();
    let nimble = nim
        .toolchain()
        .unwrap()
        .locate("")
        .expect("nimble is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let pkg = final_forge::designer::packages::read_package(
        &Path::new(ccl::SOURCE_DIR).join("packages").join("gauges"),
    )
    .unwrap();
    let runtime = lang::capi::Runtime::with_packages(vec![pkg]);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _job = final_forge::designer::build::start_steps(
        runtime.steps(&lang::cargo_program()),
        None,
        Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
    );
    let mut events = Vec::new();
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(2400))
            .expect("the runtime build ends");
        let done = matches!(e, BuildEvent::Finished { .. });
        events.push(e);
        if done {
            break;
        }
    }
    assert!(
        matches!(
            events.last(),
            Some(BuildEvent::Finished { success: true, .. })
        ),
        "{}",
        show(&events)
    );
    let classes = std::fs::read_to_string(runtime.nim_dir().join("ccl_classes.nim")).unwrap();
    assert!(classes.contains("  Gauge* = object of Component") && classes.contains("proc register*(app: App, T: typedesc[Gauge]) = check ccl_register_packages(app.raw)"), "Gauge is typed");
    let zig_classes = std::fs::read_to_string(runtime.zig_dir().join("ccl_classes.zig")).unwrap();
    assert!(
        zig_classes.contains("pub const Gauge = struct {")
            && zig_classes.contains("try ccl.check(ccl_register_packages(app.raw));"),
        "Gauge is typed in Zig"
    );
    // A Nim program using it, typed.
    let dir = scratch("nimpkg");
    std::fs::write(
        dir.join("main.nim"),
        "import ccl, ccl_classes\n\nlet app = newApp()\napp.register(Form)\napp.register(Gauge)\nlet f = app.loadForm(\"object Form1: Form\\n  object Gauge1: Gauge\\n    Left = 8\\n  end\\nend\\n\")\nlet g = asGauge(f.find(\"Gauge1\"))\necho \"gauge: \", g.className, \" \", g.left\n",
    )
    .unwrap();
    let nim_exe = nimble.with_file_name(format!("nim{}", std::env::consts::EXE_SUFFIX));
    let nim_exe = if nim_exe.is_file() {
        nim_exe
    } else {
        lang::find_on_path("nim").unwrap()
    };
    let out = std::process::Command::new(nim_exe)
        .args(["c", "-r", "--hints:off"])
        .args(lang::nim::runtime_switches(&runtime))
        .arg(format!("--nimcache:{}", dir.join("nimcache").display()))
        .arg("main.nim")
        .current_dir(&dir)
        .env("CCL_WIDGETSET", "text")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success() && text.contains("gauge: Gauge 8"),
        "{text}"
    );
    finish(&dir);
}

// ---- the runtime is made once: the next project finds it cached ----------------------

/// Runs the runtime's steps; the build's status lines and whether it succeeded.
fn run_runtime_steps(runtime: &lang::capi::Runtime) -> (bool, Vec<String>, Duration) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let started = Instant::now();
    let _job = final_forge::designer::build::start_steps(
        runtime.steps(&lang::cargo_program()),
        None,
        Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
    );
    let mut lines = Vec::new();
    loop {
        match rx
            .recv_timeout(Duration::from_secs(2400))
            .expect("the runtime build ends")
        {
            BuildEvent::Status(s) => lines.push(s),
            BuildEvent::Message(m) => lines.push(format!("{}: {}", m.level, m.text)),
            BuildEvent::Finished { success, .. } => return (success, lines, started.elapsed()),
        }
    }
}

#[test]
#[ignore = "external: cargo build of the CCL runtime"]
fn the_runtime_of_a_second_project_is_not_compiled_again() {
    final_forge::register_languages();
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // The first project's build brings it up to date (a cache from an older Final Forge is checked by cargo once and stamped).
    let first = lang::capi::Runtime::with_packages(Vec::new());
    let (ok, lines, _) = run_runtime_steps(&first);
    assert!(ok, "{lines:#?}");
    // A second project with the same (empty) package set: no cargo at all.
    let project = scratch("second-project");
    let second = lang::capi::Runtime::for_project(&project);
    assert_eq!(second.root, first.root);
    let (ok, lines, took) = run_runtime_steps(&second);
    assert!(ok, "{lines:#?}");
    assert!(
        lines.iter().any(|l| l.contains("up to date (cached")),
        "{lines:#?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("Compiling") || l.contains("Finished")),
        "cargo ran: {lines:#?}"
    );
    assert!(took < Duration::from_secs(10), "the check takes {took:?}");
    finish(&project);
}

// ---- every template builds ---------------------------------------------------------------

fn failed_messages(events: &[BuildEvent]) -> String {
    events
        .iter()
        .filter_map(|e| {
            if let BuildEvent::Message(m) = e {
                Some(format!("{m:?}"))
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn finished_ok(events: &[BuildEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, BuildEvent::Finished { success: true, .. }))
}

fn tool_on_path(name: &str) -> bool {
    lang::locate_program("", name, &[]).is_some()
}

/// Makes `key` in a project folder named `folder` (spaces allowed: Windows users have them) and builds it.
fn template_builds(
    language: &dyn Language,
    tool: &Path,
    key: &str,
    folder: &str,
) -> (PathBuf, Option<PathBuf>) {
    let root = scratch(&format!("tpl-{key}"));
    let dir = root.parent().unwrap().join(folder);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    language
        .create_from_template(key, &dir)
        .unwrap_or_else(|e| panic!("{key}: {e}"));
    let (events, exe) = build(language, &dir, tool);
    assert!(
        finished_ok(&events),
        "{key} does not build:\n{}\n{}",
        show(&events),
        failed_messages(&events)
    );
    (dir, exe)
}

#[test]
#[ignore = "external: nim+zig, builds every template"]
fn every_nim_and_zig_template_builds_and_its_tests_pass() {
    final_forge::register_languages();
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // (The Python modules are tested with pytest.)
    let python = ["python3", "python"].iter().any(|p| {
        std::process::Command::new(p)
            .args(["-m", "pytest", "--version"])
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let node = tool_on_path("node");
    let lua = ["lua", "lua5.4", "lua5.5", "lua54", "lua55"]
        .iter()
        .any(|l| tool_on_path(l));
    for id in ["nim", "zig"] {
        let language = lang::by_id(id).unwrap();
        let tool = language
            .toolchain()
            .unwrap()
            .locate("")
            .unwrap_or_else(|| panic!("{id} is installed"));
        for t in language.templates().iter().filter(|t| !t.form) {
            // The tools a polyglot module is tested with.
            let needs = if t.key.contains("python") {
                python
            } else if t.key.contains("node") {
                node
            } else if t.key.contains("lua") {
                lua
            } else {
                true
            };
            if !needs {
                eprintln!("{}: its host language is not installed: skipped", t.key);
                continue;
            }
            // A folder with a space in its name, as a Windows user's often is.
            let (dir, exe) = template_builds(language, &tool, t.key, "my project");
            if t.runs {
                // The console program: it greets whoever the argument names.
                let exe = exe.unwrap_or_else(|| panic!("{}: no program", t.key));
                let out = std::process::Command::new(&exe)
                    .arg("Final Forge")
                    .current_dir(&dir)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
                let text = String::from_utf8_lossy(&out.stdout).to_string()
                    + &String::from_utf8_lossy(&out.stderr);
                assert!(
                    out.status.success() && text.contains("Final Forge"),
                    "{}: {text}",
                    t.key
                );
            }
            if t.key.ends_with("_library") || t.key.ends_with("_console") {
                let (_ids, results) = run_tests(language, &dir, &tool);
                assert!(
                    results.iter().all(|(_, s)| s == "passed"),
                    "{}: {results:?}",
                    t.key
                );
            }
            finish(&dir);
        }
    }
}

#[test]
#[ignore = "external: nim+nimble"]
fn a_nim_debug_build_compiles_without_nimble_and_links_ccl_as_a_shared_library() {
    final_forge::register_languages();
    let nim = lang::by_id("nim").unwrap();
    let nimble = nim
        .toolchain()
        .unwrap()
        .locate("")
        .expect("nimble is installed");
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("nimfast");
    let rfm = nim.create_from_template("nim_application", &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let main = units.main_file(&dir).unwrap();
    let m = std::fs::read_to_string(&main).unwrap().replace(
        "app.run()\n",
        "import std/os\nif getEnv(\"CCL_SELFTEST\") != \"\":\n  echo \"selftest: \", app.mainForm[\"Caption\"]\nelse:\n  app.run()\n",
    );
    std::fs::write(&main, m).unwrap();
    let built = |want: &str| {
        let (events, exe) = build(nim, &dir, &nimble);
        let log = show(&events);
        let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
        assert!(log.contains(want), "{want}:\n{log}");
        selftest_size(&exe, &dir)
    };
    let runtime = lang::capi::Runtime::for_project(&dir);
    if lang::nim_build::shared_files(&runtime.lib_dir(), lang::install::Platform::current())
        .is_empty()
    {
        built("Debug build: nim c (the package needs nothing from nimble), CCL linked statically");
        eprintln!("no shared CCL library on this platform: only the static link checked");
        finish(&dir);
        return;
    }
    // The first build makes the runtime (with its shared library): the program links it and starts
    // without any library path set.
    let small = built(
        "Debug build: nim c (the package needs nothing from nimble), CCL linked as a shared library",
    );
    // The same compile with the static link (Release's, and a runtime's without the shared library),
    // to another program beside it: the runtime the other tests share is left as it is.
    let text = std::fs::read_to_string(lang::nim::nimble_path(&dir).unwrap()).unwrap();
    let exe = dir
        .join("bin")
        .join(format!("static{}", std::env::consts::EXE_SUFFIX));
    let nim_exe = nimble.with_file_name(format!("nim{}", std::env::consts::EXE_SUFFIX));
    let mut flags = lang::nim::c_compiler_switches(&dir);
    flags.push("--nimcache:nimcache/build".into());
    let lang::nim_build::Compile::Nim {
        nim: compiler,
        args,
    } = lang::nim_build::compile(
        &dir,
        &text,
        &exe,
        false,
        Some(&nim_exe),
        &flags,
        lang::nim_build::CclLink::Static,
    )
    else {
        panic!("a plain package is compiled by nim");
    };
    let out = std::process::Command::new(compiler)
        .args(&args)
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let large = selftest_size(&exe, &dir);
    assert!(small * 5 < large, "shared {small} bytes, static {large}");
    finish(&dir);
}

/// The program's size once it has run its selftest (the main form's caption, set by OnCreate).
fn selftest_size(exe: &Path, dir: &Path) -> u64 {
    let out = run_selftest(exe, dir);
    assert!(out.contains("selftest: Form1 - set by OnCreate"), "{out}");
    std::fs::metadata(exe).unwrap().len()
}

#[test]
#[ignore = "external: nimble"]
fn a_module_nim_cannot_find_is_left_to_nimble() {
    final_forge::register_languages();
    let nim = lang::by_id("nim").unwrap();
    let nimble = nim
        .toolchain()
        .unwrap()
        .locate("")
        .expect("nimble is installed");
    let dir = scratch("nimmissing");
    let main = nim.create_from_template("nim_console", &dir).unwrap();
    let text = std::fs::read_to_string(&main).unwrap();
    std::fs::write(&main, format!("import nosuchpackage\n{text}")).unwrap();
    let (events, exe) = build(nim, &dir, &nimble);
    let log = show(&events);
    assert!(exe.is_none(), "{log}");
    let errors: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            BuildEvent::Message(m) if m.text.contains("cannot open file: nosuchpackage") => Some(m),
            _ => None,
        })
        .collect();
    // Tried with nim (a status line), then reported once, by nimble (its own lines say so).
    assert!(
        log.contains("Debug build: nim c") && errors.len() == 1 && log.contains("Building"),
        "{log}"
    );
    finish(&dir);
}
