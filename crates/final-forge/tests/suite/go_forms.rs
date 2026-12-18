//! Go applications with forms through the IDE's own code: the New Items
//! template, a form designed (a button, an edit, a label, the button's
//! click and the edit's key-down handled) as the designer saves it and
//! keeps its unit, the Go build (the CCL runtime first, then `go build`
//! with cgo pointed at its library), the program run headless with its
//! handler.
//!
//! The build tests are `#[ignore]`d (`external:`) and fail where Go, a C compiler or the Rust toolchain
//! (for the CCL runtime) is missing; `FINAL_FORGE_RUNTIME_DIR` keeps the
//! runtime in a folder of the test run's choosing, `RS_GO_KEEP` keeps the
//! project.

use crate::support_ide::scratch_in;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use ccl::reflect::Value;
use final_forge::designer::build::BuildEvent;
use final_forge::lang::go::Go;
use final_forge::lang::go_forms::{self, GoUnits};
use final_forge::lang::{FormUnits, Language};

/// One build of the shared runtime at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-go", name, "project1")
}

fn finish(dir: &Path) {
    if std::env::var_os("RS_GO_KEEP").is_some() {
        eprintln!("kept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The designer's part: Form1 with Button1 (OnClick), Edit1 (OnKeyDown)
/// and Label1, saved to `rfm`; the unit brought up to date as Save All does.
fn design(dir: &Path, rfm: &Path) -> PathBuf {
    let units = &GoUnits;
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

/// A designed application made from the template: the project, its
/// form and its unit.
fn designed(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(name);
    let template = Go
        .templates()
        .iter()
        .find(|t| t.form)
        .expect("a Go application template");
    assert_eq!(template.key, "go_application");
    let rfm = Go.create_from_template(template.key, &dir).unwrap();
    assert_eq!(rfm, dir.join("unit1.rfm"));
    // The template binds the form's OnCreate (the designer rewrites the form below).
    assert!(
        std::fs::read_to_string(&rfm)
            .unwrap()
            .contains("  Caption = 'Form1'\n  OnCreate = FormCreate\n")
    );
    let unit = design(&dir, &rfm);
    (dir, rfm, unit)
}

#[test]
fn a_go_application_is_designed() {
    final_forge::register_languages();
    let (dir, _rfm, unit) = designed("design");
    let go_mod = std::fs::read_to_string(dir.join("go.mod")).unwrap();
    assert!(
        go_mod.contains("module project1\n")
            && go_mod.contains("require ccl v0.0.0")
            && go_mod.contains("replace ccl => \""),
        "{go_mod}"
    );
    assert!(go_forms::uses_ccl(&dir));
    let code = std::fs::read_to_string(&unit).unwrap();
    // The template's OnCreate: bound in the .rfm, written with its property setter in the unit.
    assert!(
        code.contains("FormCreate(form *Form1, sender ccl.Form) {\n\t// OnCreate runs once")
            && code.contains("\n\tform.SetCaption(\"Form1 - set by OnCreate\")\n}"),
        "{code}"
    );
    assert!(
        code.contains("func (h *Form1Handlers) Button1Click(form *Form1, sender ccl.Button) {\n}"),
        "{code}"
    );
    assert!(code.contains("func (h *Form1Handlers) Edit1KeyDown(form *Form1, sender ccl.Edit, args ccl.KeyArgs) {\n}"), "{code}");
    let module = std::fs::read_to_string(go_forms::form_module_path(&unit)).unwrap();
    for needle in [
        "ccl.Form\n",
        "Edit1   ccl.Edit",
        "Button1 ccl.Button",
        "Label1  ccl.Label",
        "//go:embed unit1.rfm",
        "\"Button1Click\"",
        "func CreateForm1(app *ccl.App, handlers any) (*Form1, error)",
    ] {
        assert!(module.contains(needle), "{needle} in {module}");
    }
    let main = std::fs::read_to_string(dir.join("main.go")).unwrap();
    assert_eq!(GoUnits.project_units(&main), ["unit1"]);
    assert!(
        main.contains("check(RegisterForm1(app))")
            && main.contains("must(CreateForm1(app, unit1_handlers))"),
        "{main}"
    );
    // The handlers are found again from the code.
    let mut hs: Vec<_> = GoUnits
        .handlers(&code)
        .into_iter()
        .map(|h| (h.method, h.sender, h.args))
        .collect();
    hs.sort();
    let want = [
        ("Button1Click", "Button", "()"),
        ("Edit1KeyDown", "Edit", "KeyArgs"),
        ("FormCreate", "Form", "()"),
    ]
    .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(hs, want);
    // The tools the build wants, as the build finds them.
    let env = go_forms::cgo_env(
        &final_forge::lang::capi::Runtime::for_project(&dir),
        &go_forms::CCompiler {
            cc: String::new(),
            path: None,
            zig: false,
        },
        &[],
    );
    assert!(
        env.iter().any(|(k, v)| k == "CGO_ENABLED" && v == "1")
            && env.iter().any(|(k, v)| k == "CGO_LDFLAGS"
                && ["libccl.", "ccl.lib", "ccl.dll", "-lccl"]
                    .iter()
                    .any(|n| v.contains(n))),
        "{env:?}"
    );
    finish(&dir);
}

/// Builds the project in `dir` with the Go build, as F9 does: the events,
/// and the program when it built.
fn build(dir: &Path, go: &Path) -> (Vec<BuildEvent>, Option<PathBuf>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _job = Go
        .build(
            dir,
            "debug",
            go,
            Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
        )
        .expect("a build");
    let mut events = Vec::new();
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(1800))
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

#[test]
#[ignore = "external: go, a C compiler and cargo"]
fn a_go_application_is_built_and_run() {
    final_forge::register_languages();
    let Some(go) = Go.toolchain().unwrap().locate("") else {
        panic!("go is not installed");
    };
    if let Err(why) = go_forms::find_c_compiler("", &[]) {
        panic!("no C compiler for cgo ({why})");
    }
    assert!(
        final_forge::designer::toolchain::cargo().is_some(),
        "cargo is not installed (the CCL runtime is built with it)"
    );
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, _rfm, unit) = designed("run");
    // The code you write in the handlers.
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen("sender ccl.Button) {\n}", "sender ccl.Button) {\n\tform.Label1.SetCaption(\"Hello, \" + form.Edit1.Text())\n\tfmt.Println(\"clicked\")\n}", 1);
    let text = text.replacen(
        "args ccl.KeyArgs) {\n}",
        "args ccl.KeyArgs) {\n\tif args.Key() == 13 {\n\t\tform.Button1.Click()\n\t}\n}",
        1,
    );
    let text = text.replacen("import \"ccl\"", "import (\n\t\"fmt\"\n\n\t\"ccl\"\n)", 1);
    assert!(
        text.contains("fmt.Println(\"clicked\")") && text.contains("args.Key() == 13"),
        "{text}"
    );
    std::fs::write(&unit, &text).unwrap();
    // A selftest in place of the message loop.
    let main = dir.join("main.go");
    let m = std::fs::read_to_string(&main).unwrap().replace("_ = must(CreateForm1(", "form1 := must(CreateForm1(").replace(
        "\tcheck(app.Run())\n",
        "\tif os.Getenv(\"CCL_SELFTEST\") != \"\" {\n\t\tform1.Edit1.SetText(\"Go\")\n\t\tcheck(form1.Button1.Click())\n\t\tfmt.Println(\"selftest:\", form1.Label1.Caption())\n\t\treturn\n\t}\n\tcheck(app.Run())\n",
    );
    std::fs::write(&main, m).unwrap();

    let (events, exe) = build(&dir, &go);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    let out = std::process::Command::new(&exe)
        .current_dir(&dir)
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
    assert!(
        text.contains("clicked") && text.contains("selftest: Hello, Go"),
        "{text}"
    );
    finish(&dir);
}

#[test]
fn without_a_c_compiler_the_build_says_what_to_install() {
    final_forge::register_languages();
    // A compiler that is not there is an explanation, not a Go error.
    let err = go_forms::find_c_compiler("rs-no-such-compiler-xyz", &[]).unwrap_err();
    assert!(
        err.contains("rs-no-such-compiler-xyz")
            && err.contains("was not found")
            && err.contains("C compiler"),
        "{err}"
    );
    let hint = go_forms::install_hint();
    assert!(hint.contains("C compiler"), "{hint}");
    if cfg!(windows) {
        assert!(
            hint.contains("WinLibs")
                && hint.contains("zig cc -target x86_64-windows-gnu")
                && hint.contains("MSVC"),
            "{hint}"
        );
    }
}

/// Every Go template that has no form builds and its tests pass, in a folder with a space in its
/// name (as a Windows user's often has), built the way F9 builds; the console program runs.
#[test]
#[ignore = "external: go, a C compiler and cargo"]
fn every_go_template_without_a_form_builds_and_its_tests_pass() {
    final_forge::register_languages();
    let Some(go) = Go.toolchain().unwrap().locate("") else {
        panic!("go is not installed");
    };
    for t in Go.templates().iter().filter(|t| !t.form) {
        let root = scratch(&format!("tpl-{}", t.key));
        let dir = root.parent().unwrap().join("my project");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Go.create_from_template(t.key, &dir)
            .unwrap_or_else(|e| panic!("{}: {e}", t.key));
        let (events, exe) = build(&dir, &go);
        let log = show(&events);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Finished { success: true, .. })),
            "{} does not build:\n{log}",
            t.key
        );
        if t.key == "go_console" || t.key == "go_cli" {
            let exe = exe.unwrap_or_else(|| panic!("{}: no program\n{log}", t.key));
            let out = std::process::Command::new(&exe)
                .current_dir(&dir)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
            assert!(
                out.status.success() || t.key == "go_cli",
                "{}: {}{}",
                t.key,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let out = std::process::Command::new(&go)
            .args(["test", "-count=1", "./..."])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{} tests:\n{}{}",
            t.key,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        finish(&dir);
    }
}
