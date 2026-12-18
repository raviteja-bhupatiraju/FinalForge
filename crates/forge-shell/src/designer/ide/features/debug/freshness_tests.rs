use super::*;
use ccl::widgetsets::text::TextWidgetset;

fn with_debug(f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App)) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    app.show_form(ide);
    app.sync();
    features::with_feature::<DebugFeature, _>(&mut app, ide.id(), f).unwrap();
}

fn variable(name: &str, reference: i64) -> Variable {
    Variable {
        name: name.into(),
        value: "old".into(),
        type_name: Some("OldType".into()),
        reference,
        evaluate_name: Some(name.into()),
        memory_reference: Some("0x1000".into()),
        named_variables: None,
        indexed_variables: None,
    }
}

#[test]
fn late_locals_and_watches_cannot_repopulate_a_running_session() {
    with_debug(|d, ide, app| {
        d.phase = Phase::Paused;
        d.state.watches.push("late".into());
        d.refresh_watches(ide, app);
        let scope = d.tag(Tag::Scope {
            epoch: d.epoch,
            node: None,
        });
        let watch = d.tag(Tag::Watch {
            epoch: d.epoch,
            index: 0,
        });
        d.resumed(ide, app);
        let locals = d.locals_rows(app);
        let watches = d.watch_rows(app);
        d.variables_arrived(ide, app, scope, vec![variable("late", 0)]);
        d.evaluated(ide, app, watch, Ok(variable("late", 0)));
        assert_eq!(d.locals_rows(app), locals);
        assert_eq!(d.watch_rows(app), watches);
        assert_eq!(d.phase, Phase::Running);
    });
}

#[test]
fn a_late_stack_response_cannot_restore_the_paused_frame() {
    with_debug(|d, ide, app| {
        d.phase = Phase::Paused;
        d.thread_id = Some(1);
        d.resumed(ide, app);
        d.handle(
            ide,
            app,
            SessionEvent::Stack {
                thread_id: 1,
                frames: vec![StackFrame {
                    id: 9,
                    can_restart: None,
                    name: "late_frame".into(),
                    path: None,
                    line: 1,
                    column: 1,
                    instruction_pointer: None,
                }],
            },
        );
        assert!(d.frames.is_empty());
        assert!(d.exec.is_none());
        assert_eq!(d.phase, Phase::Running);
    });
}

#[test]
fn assigned_aggregates_replace_their_old_children_and_metadata() {
    for pane in [Pane::Locals, Pane::Watches] {
        for reference in [202, 0] {
            with_debug(|d, ide, app| {
                d.phase = Phase::Paused;
                let tree = match pane {
                    Pane::Locals => d.ui.locals,
                    Pane::Watches => d.ui.watches,
                }
                .unwrap();
                let node = app[tree].items_mut().add(None, "object = old");
                let child = app[tree].items_mut().add(Some(node), "old child");
                let grandchild = app[tree].items_mut().add(Some(child), "old grandchild");
                let map = match pane {
                    Pane::Locals => &mut d.ui.local_vars,
                    Pane::Watches => &mut d.ui.watch_vars,
                };
                map.insert(node, variable("object", 101));
                map.insert(child, variable("old_child", 102));
                map.insert(grandchild, variable("old_grandchild", 103));
                let tag = d.tag(Tag::SetValue {
                    pane,
                    node,
                    name: "object".into(),
                    type_name: Some("OldType".into()),
                    old: "object = old".into(),
                });
                let mut replacement = variable("", reference);
                replacement.value = "new".into();
                replacement.type_name = Some("NewType".into());
                replacement.memory_reference = Some("0x2000".into());
                replacement.evaluate_name = None;
                d.value_set(ide, app, tag, Ok(replacement));
                let map = match pane {
                    Pane::Locals => &d.ui.local_vars,
                    Pane::Watches => &d.ui.watch_vars,
                };
                let stored = map.get(&node).unwrap();
                assert_eq!(stored.reference, reference);
                assert_eq!(stored.type_name.as_deref(), Some("NewType"));
                assert_eq!(stored.memory_reference.as_deref(), Some("0x2000"));
                assert_eq!(stored.evaluate_name.as_deref(), Some("object"));
                assert!(!map.contains_key(&child));
                assert!(!map.contains_key(&grandchild));
                assert!(!app[tree].items().is_alive(child));
                let row = app[tree].items().get(node).unwrap();
                assert_eq!(row.data, u64::try_from(reference).unwrap());
                assert_eq!(row.lazy, reference > 0);
                assert!(row.children().is_empty());
            });
        }
    }
}

#[path = "paging_tests.rs"]
mod paging_tests;

fn paging_session(client: crate::debug::dap::DapClient) -> crate::debug::DebugSession {
    crate::debug::DebugSession::with_client(
        client,
        crate::debug::SessionConfig {
            adapter: crate::debug::Adapter {
                kind: crate::debug::AdapterKind::LldbDap,
                program: "fake".into(),
                args: Vec::new(),
            },
            attach: false,
            arguments: serde_json::json!({}),
            cwd: None,
            function_breakpoints: Vec::new(),
            exception_filters: Vec::new(),
            path_map: None,
            exception_options: Vec::new(),
            user_function_breakpoints: Vec::new(),
        },
        Vec::new(),
    )
}

#[test]
fn local_path_in_prefers_the_open_documents_spelling() {
    // LSPDBG-13
    let doc = PathBuf::from("/work/Proj/src/main.rs");
    let known = vec![(doc.clone(), doc.clone())];
    assert_eq!(local_path_in(&known, &doc), doc);
    assert_eq!(
        local_path_in(&known, Path::new("/rustc/lib/core.rs")),
        PathBuf::from("/rustc/lib/core.rs")
    );
}
