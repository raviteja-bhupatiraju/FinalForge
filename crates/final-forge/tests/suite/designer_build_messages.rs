//! The Messages pane after a build.

use ccl::prelude::*;

#[test]
fn a_failed_build_fills_the_messages_pane() {
    final_forge::register_languages();
    use ccl::stdctrls::ListBox;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let pane = app.get::<Ide>(ide).unwrap().messages_pane.unwrap();
    assert!(
        !app.control(pane.id()).unwrap().ctl().visible(),
        "hidden until there is something to show"
    );
    use final_forge::designer::build::BuildEvent;
    use final_forge::designer::codegen::BuildMessage;
    let msg = |level: &str, line: usize, text: &str| BuildMessage {
        level: level.into(),
        text: text.into(),
        file: Some("proj/src/unit1.rs".into()),
        line,
        column: 5,
        detail: String::new(),
    };
    // The build reports line by line, as cargo prints.
    for ev in [
        BuildEvent::Status("Compiling app v0.1.0 (C:\\proj)".into()),
        BuildEvent::Message(msg("warning", 7, "unused variable: `a`")),
        BuildEvent::Message(msg(
            "error[E0425]",
            12,
            "cannot find value `x` in this scope",
        )),
    ] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.build_event(app, ev));
    }
    assert!(
        app.control(pane.id()).unwrap().ctl().visible(),
        "shown as soon as there is output"
    );
    let list = app.get::<Ide>(ide).unwrap().messages.unwrap();
    assert_eq!(app[list].items().len(), 3);
    assert_eq!(
        app[list].items().get(2).unwrap(),
        "[rustc Error] unit1.rs(12,5): E0425 cannot find value `x` in this scope"
    );
    let done = BuildEvent::Finished {
        success: false,
        executable: None,
        elapsed: std::time::Duration::from_millis(1500),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.build_event(app, done));
    let lb = app.get::<ListBox>(list).unwrap();
    assert_eq!(lb.items().len(), 4);
    assert_eq!(
        lb.items().get(3).unwrap(),
        "Failed. 1 error(s), 1 warning(s). Elapsed time: 00:00:01.5"
    );
    assert_eq!(lb.item_index(), 2, "the first error is selected");
    assert!(
        app.get::<Ide>(ide)
            .unwrap()
            .last_message
            .contains("1 error")
    );
    assert!(!app.get::<Ide>(ide).unwrap().building);
}

#[test]
fn a_good_build_reports_its_time_and_the_program_s_size() {
    final_forge::register_languages();
    use ccl::stdctrls::ListBox;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::build::BuildEvent;
    use final_forge::designer::ide::Ide;
    let dir = std::env::temp_dir().join(format!("rs-size-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("app.exe");
    std::fs::write(&exe, vec![0u8; 1536]).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let done = BuildEvent::Finished {
        success: true,
        executable: Some(exe),
        elapsed: std::time::Duration::from_millis(12_340),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.build_event(app, done));
    let list = app.get::<Ide>(ide).unwrap().messages.unwrap();
    let lb = app.get::<ListBox>(list).unwrap();
    assert_eq!(
        lb.items().get(lb.items().len() - 1).unwrap(),
        "Success. 0 error(s), 0 warning(s). Elapsed time: 00:00:12.3, size: 1.5 KB"
    );
    let status = &app.get::<Ide>(ide).unwrap().last_message;
    assert!(status.contains("in 12.3 s, 1.5 KB"), "{status}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn messages_name_the_tool_that_reported_them() {
    use final_forge::designer::codegen::BuildMessage;
    use final_forge::designer::ide::tool_message;
    let m = BuildMessage {
        level: "warning".into(),
        text: "The package list for 'hackage.haskell.org' does not exist.".into(),
        file: None,
        line: 0,
        column: 0,
        detail: String::new(),
    };
    // The label is the program of the language's toolchain: a Haskell build labels every row
    // `ghc`, cabal's own lines (as this one) too.
    final_forge::register_languages();
    let haskell = final_forge::lang::by_id("haskell")
        .and_then(|l| l.toolchain())
        .map(|t| t.program());
    assert_eq!(haskell, Some("ghc"));
    assert_eq!(
        tool_message(&m, "ghc"),
        "[ghc Warning] The package list for 'hackage.haskell.org' does not exist."
    );
    assert_eq!(
        tool_message(&m, "nimble"),
        "[nimble Warning] The package list for 'hackage.haskell.org' does not exist."
    );
    for rust in ["cargo", "rustup", "build-android", "the build", ""] {
        assert!(
            tool_message(&m, rust).starts_with("[rustc Warning] "),
            "{rust}"
        );
    }
}
