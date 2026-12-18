//! Debug > Download Debug Adapter for real: CodeLLDB's latest release
//! looked up on GitHub, downloaded, checked against its SHA-256 and
//! unpacked by the IDE's own command (the dialogs answered Yes), then a
//! real program debugged with the adapter it installed.  Ignored: it
//! fetches about 50 MB.  Run it with `FINAL_FORGE_ADAPTERS_DIR` set to a
//! folder of its own (the download goes there, not into the user's):
//!
//! ```text
//! FINAL_FORGE_ADAPTERS_DIR=/tmp/rs-adapters cargo test -p final-forge --test suite debug_download -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::debug::{self, AdapterKind, install};
use final_forge::designer::ide::features;
use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App) -> R,
) -> R {
    features::with_feature::<DebugFeature, _>(app, ide.id(), f)
        .expect("the debug feature is installed")
}

/// Pumps (and polls the session and the fetch) until `cond` holds.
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
        with(app, ide, |f, ide, app| {
            f.poll(ide, app);
            f.poll_fetch(ide, app);
        });
        if cond(app[ide].feature::<DebugFeature>().unwrap(), app) {
            return;
        }
        if t.elapsed() > Duration::from_secs(secs) {
            let f = app[ide].feature::<DebugFeature>().unwrap();
            panic!(
                "timed out waiting for {what}; phase {:?}; status {:?}; console {:?}",
                f.phase,
                app[ide].last_message,
                f.console_lines(app)
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs the internet"]
fn download_debug_adapter_fetches_codelldb_and_debugs_with_it() {
    final_forge::register_languages();
    let Some(adapters) = std::env::var_os("FINAL_FORGE_ADAPTERS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
    else {
        panic!("set FINAL_FORGE_ADAPTERS_DIR to a folder of its own: the download goes there");
    };
    let _ = std::fs::remove_dir_all(&adapters);
    assert_eq!(install::codelldb_dir(), Some(adapters.join("codelldb")));
    assert!(install::installed_codelldb().is_none());

    // The release this platform gets.
    let release = install::query_latest().expect("the latest CodeLLDB release");
    eprintln!(
        "CodeLLDB {}: {} ({} bytes, sha256 {:?})",
        release.version, release.url, release.size, release.sha256
    );
    assert!(release.sha256.is_some(), "GitHub publishes its SHA-256");

    // Debug > Download Debug Adapter: looked up, asked (Yes), downloaded,
    // checked and unpacked on a worker thread.
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(dbg::DOWNLOAD_ADAPTER)))
    });
    assert!(app[ide].feature::<DebugFeature>().unwrap().fetching());
    wait_for(&mut app, ide, 900, "the download", |f, _| !f.fetching());
    let console = app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .console_lines(&app);
    eprintln!("console: {console:#?}");
    assert!(
        console.iter().any(|l| l.starts_with(&format!(
            "Downloading CodeLLDB {} from https://",
            release.version
        ))),
        "{console:?}"
    );
    let exe = install::installed_codelldb().unwrap_or_else(|| panic!("installed: {console:?}"));
    assert!(exe.starts_with(&adapters), "{}", exe.display());
    assert!(
        console
            .iter()
            .any(|l| *l == format!("CodeLLDB is installed: {}", exe.display())),
        "{console:?}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(
            std::fs::metadata(&exe).unwrap().permissions().mode() & 0o111 != 0,
            "executable"
        );
    }
    // The adapter search finds it (by its path, as Tools > Options gives it).
    let found = debug::adapters::find(AdapterKind::CodeLldb, &exe.to_string_lossy()).unwrap();
    assert_eq!(found.program, exe);

    // A real program debugged with it: a stop, locals, Rust values.
    let dir = std::env::temp_dir().join(format!("ccl_ide_debug_download_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"dbgdl\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let main = dir.join("src").join("main.rs");
    std::fs::write(&main, "fn main() {\n    let n = 5;\n    let v = vec![1, 2, 3];\n    let s = String::from(\"hello\");\n    let total = n + v.len() as i32;\n    println!(\"{total} {s}\");\n}\n").unwrap();
    let target = std::env::temp_dir().join("ccl_ide_debug_download_target");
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
    let program = target
        .join("debug")
        .join(format!("dbgdl{}", std::env::consts::EXE_SUFFIX));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_ADAPTER, "codelldb");
        i.set_feature_setting(
            app,
            &dbg::path_setting(AdapterKind::CodeLldb),
            exe.to_string_lossy().to_string(),
        );
    });
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 5)
    });
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &program, &dir, final_forge::lang::rust(), None)
    });
    wait_for(
        &mut app,
        ide,
        90,
        "a stop under the downloaded CodeLLDB",
        |f, app| {
            f.phase == Phase::Paused
                && f.locals_rows(app)
                    .iter()
                    .any(|(_, t)| t.starts_with("total = 8"))
        },
    );
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(
        f.session.as_ref().unwrap().adapter().program,
        exe,
        "the downloaded adapter"
    );
    let locals: Vec<String> = f
        .locals_rows(&app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .collect();
    eprintln!("Locals under the downloaded CodeLLDB: {locals:#?}");
    let row = |name: &str| {
        locals
            .iter()
            .find(|t| t.starts_with(&format!("{name} = ")))
            .cloned()
            .unwrap_or_default()
    };
    assert!(row("v").contains("size=3"), "{locals:?}");
    assert!(row("s").contains("\"hello\""), "{locals:?}");
    assert!(
        !f.console_lines(&app)
            .iter()
            .any(|l| l.contains("Could not find LLDB data formatters"))
    );
    assert_eq!(f.frames.first().map(|fr| fr.line), Some(6));
    // (A breakpoint on `println!` can have two locations: Continue may stop
    // on the line once more.)
    for _ in 0..3 {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(dbg::CONTINUE)))
        });
        wait_for(&mut app, ide, 30, "the next stop or the end", |f, _| {
            matches!(f.phase, Phase::Idle | Phase::Paused)
        });
        if app[ide].feature::<DebugFeature>().unwrap().phase == Phase::Idle {
            break;
        }
    }
    wait_for(&mut app, ide, 30, "the end", |f, _| f.phase == Phase::Idle);
    assert!(
        app[ide]
            .feature::<DebugFeature>()
            .unwrap()
            .console_lines(&app)
            .iter()
            .any(|l| l == "8 hello")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
