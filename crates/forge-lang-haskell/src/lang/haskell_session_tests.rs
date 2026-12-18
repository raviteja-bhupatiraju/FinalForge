use super::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs-hs-session-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The form project the samples have: a library beside the executable, the CCL dependency block in cabal.project.
fn form_project(name: &str) -> PathBuf {
    let d = tmp(name);
    std::fs::write(
        d.join("demo.cabal"),
        "cabal-version: 2.4\nname: demo\nversion: 0.1\nlibrary\n  exposed-modules: Counter\n  hs-source-dirs: lib\n  build-depends: base\nexecutable demo\n  main-is: Main.hs\n  hs-source-dirs: src\n  build-depends: base, ccl-ffi, demo\n",
    )
    .unwrap();
    std::fs::write(
        d.join("cabal.project"),
        format!("packages: ./*.cabal\n{}\nconstraints: ccl-ffi == 0.1.2\n-- final-forge: CCL dependency end\n", crate::lang::haskell_cache::BEGIN),
    )
    .unwrap();
    for (f, t) in [
        ("src/Main.hs", "main = pure ()\n"),
        ("src/Unit1.hs", "x = 1\n"),
        ("lib/Counter.hs", "c = 1\n"),
    ] {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), t).unwrap();
    }
    d
}

#[test]
fn the_session_is_cabal_repl_of_the_executable_in_bytecode() {
    assert_eq!(
        repl_args("demo"),
        [
            "repl",
            "-v1",
            "exe:demo",
            "-O0",
            "--repl-options=-ignore-dot-ghci",
            "--repl-options=-fbyte-code",
            "--repl-options=-v1"
        ]
    );
    // No prompt in the output, a fresh top level (CAFs) for every run, UTF-8 both ways.
    let setup = setup_lines();
    assert!(setup.contains(&r#":set prompt """#.to_string()));
    assert!(setup.contains(&":set +r".to_string()));
    assert!(
        setup
            .iter()
            .any(|l| l.contains("hSetEncoding System.IO.stdin System.IO.utf8"))
    );
}

#[test]
fn markers_close_every_request_on_both_streams() {
    let m = marker_line(7);
    assert_eq!(
        m,
        r#"System.IO.putStrLn "\n<<forge-ghci 7>>" >> System.IO.hPutStrLn System.IO.stderr "\n<<forge-ghci 7>>""#
    );
    assert_eq!(parse_marker("<<forge-ghci 7>>"), Some((7, None)));
    // The first prompt of GHCi may still stand before it.
    assert_eq!(parse_marker("ghci> <<forge-ghci 12>>"), Some((12, None)));
    assert_eq!(parse_marker("<<forge-ghci 3 exit 0>>"), Some((3, Some(0))));
    assert_eq!(
        parse_marker("<<forge-ghci 3 exit -2>>"),
        Some((3, Some(-2)))
    );
    assert_eq!(parse_marker("<<forge-ghci x>>"), None);
    assert_eq!(parse_marker("Ok, four modules loaded."), None);
}

/// `main` runs in a bound thread (CCL's message loop needs one) with the run parameters as its arguments; its end, an
/// `exitWith` or an exception, becomes the marker's exit code.
#[test]
fn the_run_is_main_in_a_bound_thread_with_its_arguments() {
    let line = run_line(9, &["a b".into(), "c\"d\\é".into()]);
    // The exact protocol, for drivers that check it outside the IDE (`--no-capture`).
    eprintln!("PROTOCOL repl {}", repl_args("demo").join(" "));
    for l in setup_lines() {
        eprintln!("PROTOCOL setup {l}");
    }
    eprintln!("PROTOCOL marker {}", marker_line(7));
    eprintln!("PROTOCOL run {line}");
    assert!(!line.contains('\n'));
    assert!(line.starts_with(r#"Control.Exception.try (System.Environment.withArgs ["a b","c\"d\\\233\&"] (Control.Concurrent.runInBoundThread Main.main))"#), "{line}");
    assert!(
        line.contains(r#"m = "\n<<forge-ghci 9 exit " ++ k ++ ">>""#),
        "{line}"
    );
    assert!(line.contains("System.Exit.ExitFailure c"));
    assert!(line.contains("System.IO.hPutStrLn System.IO.stderr m"));
    assert_eq!(haskell_string("x"), "\"x\"");
    assert_eq!(haskell_string("tab\there"), "\"tab\\9\\&here\"");
}

#[test]
fn a_load_failed_when_ghci_says_so_or_reports_an_error() {
    assert!(!load_failed(&["Ok, four modules reloaded.".into()]));
    assert!(load_failed(&["Failed, one module reloaded.".into()]));
    assert!(load_failed(&[
        "src\\Unit1.hs:58:1: error: [GHC-58481]".into()
    ]));
    assert!(load_failed(&["src/Unit1.hs:5:1: error:".into()]));
    assert!(!load_failed(&[
        "src/Unit1.hs:5:1: warning: [-Wunused]".into()
    ]));
}

/// `:r` reloads the executable's own modules; anything else (the cabal files, cabal.project with the CCL snapshot, a
/// library's sources) needs a new session, or the program would run stale code.
#[test]
fn the_session_key_changes_with_what_a_reload_does_not_cover() {
    let d = form_project("key");
    let k0 = session_key(&d);
    assert_eq!(session_key(&d), k0);
    // An edit of a unit of the executable: `:r` covers it.
    std::fs::write(d.join("src/Unit1.hs"), "x = 22\n").unwrap();
    assert_eq!(session_key(&d), k0);
    // The library is a compiled dependency of the repl: a new session.
    std::fs::write(d.join("lib/Counter.hs"), "c = 22\n").unwrap();
    let k1 = session_key(&d);
    assert_ne!(k1, k0);
    // Build products and the runtime's copy do not count.
    std::fs::create_dir_all(d.join("dist-newstyle/x")).unwrap();
    std::fs::write(d.join("dist-newstyle/x/Gen.hs"), "g = 1\n").unwrap();
    assert_eq!(session_key(&d), k1);
    // The CCL snapshot (cabal.project) and the package description.
    std::fs::write(
        d.join("cabal.project"),
        "packages: ./*.cabal\nconstraints: ccl-ffi == 0.1.3\n",
    )
    .unwrap();
    let k2 = session_key(&d);
    assert_ne!(k2, k1);
    std::fs::write(
        d.join("demo.cabal"),
        std::fs::read_to_string(d.join("demo.cabal")).unwrap() + "\n",
    )
    .unwrap();
    assert_ne!(session_key(&d), k2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_program_marker_names_the_executable() {
    let d = Path::new("/p");
    let m = marker_path(d, "demo");
    assert_eq!(m, PathBuf::from("/p/bin/demo.ghci-session"));
    assert!(is_marker(&m));
    assert!(!is_marker(Path::new("/p/bin/demo")));
    assert!(!is_marker(Path::new("/p/bin/demo-bytecode.cmd")));
}

#[test]
fn the_windows_of_the_session_are_those_of_its_process_tree() {
    // cabal (10) starts ghcup's ghc shim (11), which starts the real ghc (12) that shows the window; 20 is another program.
    let all = [(11, 10), (12, 11), (20, 1), (13, 12), (21, 20)];
    let mut tree = descendants(10, &all);
    tree.sort();
    assert_eq!(tree, [10, 11, 12, 13]);
    assert_eq!(descendants(99, &all), [99]);
}

/// A real session, when cabal and GHC are installed: a package without CCL (the protocol is the same), loaded once,
/// reloaded after an edit, a broken edit refused (no stale run), and its `main` run with arguments and an exit code.
#[test]
#[ignore = "external: ghc, cabal"]
fn a_session_reloads_and_runs_main_when_ghc_is_installed() {
    let cabal = crate::lang::haskell::find_tool("cabal", "").expect("cabal is not installed");
    assert!(
        crate::lang::haskell::find_ghc("").is_some(),
        "ghc is not installed"
    );
    let d = tmp("live");
    std::fs::write(d.join("live.cabal"), "cabal-version: 2.4\nname: live\nversion: 0.1\nexecutable live\n  main-is: Main.hs\n  hs-source-dirs: app\n  build-depends: base\n  default-language: Haskell2010\n").unwrap();
    std::fs::write(d.join("cabal.project"), "packages: .\n").unwrap();
    std::fs::create_dir_all(d.join("app")).unwrap();
    let main = |n: i32| {
        format!(
            "module Main (main) where\nimport System.Environment\nimport System.Exit\nmain :: IO ()\nmain = do\n  a <- getArgs\n  putStrLn (\"value {n} \" ++ unwords a)\n  if null a then pure () else exitWith (ExitFailure 3)\n"
        )
    };
    std::fs::write(d.join("app/Main.hs"), main(41)).unwrap();
    let never = || false;
    let mut out = Vec::new();
    reload(
        &d,
        &cabal,
        "live",
        &[],
        &mut |l: &str| out.push(l.to_string()),
        &never,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        start_run(&d, &args, move |ev| tx.lock().unwrap().send(ev).unwrap());
        let mut lines = Vec::new();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() {
                RunEvent::Stdout(l) | RunEvent::Stderr(l) => lines.push(l),
                RunEvent::Exited(code) => return (code, lines),
            }
        }
    };
    let (code, lines) = run(&[]);
    assert_eq!(code, Some(0));
    assert_eq!(lines, ["value 41"]);
    std::fs::write(d.join("app/Main.hs"), main(42)).unwrap();
    reload(&d, &cabal, "live", &[], &mut |_: &str| {}, &never).unwrap();
    let (code, lines) = run(&["x y"]);
    assert_eq!(code, Some(3));
    assert_eq!(lines, ["value 42 x y"]);
    // A broken edit fails the reload, and nothing runs the old code.
    std::fs::write(d.join("app/Main.hs"), "module Main (main) where\nmain = \n").unwrap();
    let mut out = Vec::new();
    assert!(
        reload(
            &d,
            &cabal,
            "live",
            &[],
            &mut |l: &str| out.push(l.to_string()),
            &never
        )
        .is_err()
    );
    assert!(out.iter().any(|l| l.contains("error")), "{out:?}");
    // The session survives it: the fixed program loads and runs.
    std::fs::write(d.join("app/Main.hs"), main(43)).unwrap();
    reload(&d, &cabal, "live", &[], &mut |_: &str| {}, &never).unwrap();
    assert_eq!(run(&[]), (Some(0), vec!["value 43".to_string()]));
    assert!(is_alive(&d));
    end(&d);
    assert!(!is_alive(&d));
    let _ = std::fs::remove_dir_all(&d);
}

/// A CCL form program through the session, headless (the text widgetset draws the form on stdout, then waits for
/// commands): `FINAL_FORGE_GHCI_FORM_DIR` names a form project whose CCL dependency is prepared (a Forge build ran
/// once), executable `FINAL_FORGE_GHCI_FORM_EXE` (default `form-counter`).  Ignored; run it with the variable set.  Proves that GHCi
/// loads CCL through `ccl-ffi` and that `main` runs in a bound thread; ending the session ends the program.
#[test]
#[ignore = "external: ghc, cabal and FINAL_FORGE_GHCI_FORM_DIR"]
fn a_ccl_form_program_runs_in_the_session_when_a_prepared_project_is_named() {
    let d = std::env::var_os("FINAL_FORGE_GHCI_FORM_DIR")
        .map(PathBuf::from)
        .expect("FINAL_FORGE_GHCI_FORM_DIR is not set");
    let exe = std::env::var("FINAL_FORGE_GHCI_FORM_EXE").unwrap_or_else(|_| "form-counter".into());
    let cabal = crate::lang::haskell::find_tool("cabal", "").expect("cabal");
    let env = [("CCL_WIDGETSET".to_string(), "text".to_string())];
    let started = std::time::Instant::now();
    let mut out = Vec::new();
    reload(
        &d,
        &cabal,
        &exe,
        &env,
        &mut |l: &str| out.push(l.to_string()),
        &|| false,
    )
    .unwrap_or_else(|e| panic!("{e}: {out:?}"));
    eprintln!(
        "session start and load: {:.2} s",
        started.elapsed().as_secs_f64()
    );
    for round in 0..2 {
        let t = std::time::Instant::now();
        reload(&d, &cabal, &exe, &env, &mut |_: &str| {}, &|| false).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let _job = start_run(&d, &[], move |ev| tx.lock().unwrap().send(ev).unwrap());
        let mut drawn = false;
        while !drawn {
            match rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() {
                RunEvent::Stdout(l) => drawn |= l.contains("==["),
                RunEvent::Stderr(l) => eprintln!("stderr: {l}"),
                RunEvent::Exited(c) => panic!("ended before drawing the form: {c:?}"),
            }
        }
        eprintln!(
            "round {round}: :r and the form drawn in {:.2} s",
            t.elapsed().as_secs_f64()
        );
        // The text widgetset waits for commands: ending the session ends the program.
        end(&d);
        loop {
            if let RunEvent::Exited(code) =
                rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap()
            {
                assert_eq!(code, None);
                break;
            }
        }
        assert!(!is_alive(&d));
    }
}
