use super::*;
use serde_json::{Value, json};
use std::io::{BufReader, Write};

#[test]
fn variable_pages_are_bounded_retryable_and_discarded_on_resume() {
    for pane in [Pane::Locals, Pane::Watches] {
        with_debug(|d, ide, app| {
            d.phase = Phase::Paused;
            d.session = Some(paging_session(crate::debug::fake::client(Box::new(|| {}))));
            let tree = match pane {
                Pane::Locals => d.ui.locals,
                Pane::Watches => d.ui.watches,
            }
            .unwrap();
            let mut large = variable("large", 200);
            large.named_variables = Some(2);
            large.indexed_variables = Some(10_000);
            match pane {
                Pane::Locals => {
                    app[tree].items_mut().clear();
                    d.locals_variables(ide, app, None, &[large]);
                }
                Pane::Watches => {
                    d.state.watches.push("large".into());
                    d.refresh_watches(ide, app);
                    d.watch_value(ide, app, 0, Ok(large));
                }
            }
            let collection = app[tree].items().roots()[0];
            let ranges = app[tree]
                .items()
                .get(collection)
                .unwrap()
                .children()
                .to_vec();
            assert_eq!(ranges.len(), 2);
            assert_eq!(
                app[tree].items().get(ranges[0]).unwrap().text,
                "named [0..1]"
            );
            assert_eq!(
                app[tree].items().get(ranges[1]).unwrap().text,
                "indexed [0..99]"
            );
            let node = ranges[1];
            d.expand(pane, node, 200);
            let first = d.next_tag;
            d.expand(pane, node, 200);
            assert_eq!(
                d.next_tag, first,
                "duplicate expansion must not send another request"
            );
            let tag = *d
                .tags
                .iter()
                .find(|(_, t)| matches!(t, Tag::Page { node: n, .. } if *n == node))
                .unwrap()
                .0;
            app[tree].items_mut().get_mut(node).unwrap().lazy = false;
            d.paging_variables_failed(ide, app, tag, "temporary adapter failure");
            assert!(
                app[tree].items().get(node).unwrap().lazy,
                "a rejected async expansion must restore its expander"
            );
            d.expand(pane, node, 200);
            assert_ne!(d.next_tag, first, "failed requests must remain retryable");
            let tag = *d
                .tags
                .iter()
                .find(|(_, t)| matches!(t, Tag::Page { node: n, .. } if *n == node))
                .unwrap()
                .0;
            let vars: Vec<_> = (0..100).map(|i| variable(&format!("[{i}]"), 0)).collect();
            d.variables_arrived(ide, app, tag, vars);
            assert_eq!(app[tree].items().get(node).unwrap().children().len(), 100);
            let ranges = app[tree]
                .items()
                .get(collection)
                .unwrap()
                .children()
                .to_vec();
            assert_eq!(ranges.len(), 3);
            assert_eq!(
                app[tree].items().get(ranges[2]).unwrap().text,
                "indexed [100..199]"
            );
            let loaded_tag = d.next_tag;
            d.expand(pane, node, 200);
            assert_eq!(d.next_tag, loaded_tag, "loaded range must not refetch");
            d.expand(pane, ranges[2], 200);
            let tag = *d
                .tags
                .iter()
                .find(|(_, t)| matches!(t, Tag::Page { node: n, .. } if *n == ranges[2]))
                .unwrap()
                .0;
            d.resumed(ide, app);
            d.variables_arrived(ide, app, tag, vec![variable("late", 0)]);
            assert!(
                app[tree]
                    .items()
                    .get(ranges[2])
                    .unwrap()
                    .children()
                    .is_empty()
            );
        });
    }
}

#[test]
fn unknown_counts_continue_from_a_bounded_page_and_oversized_replies_allow_retry() {
    for scope in [false, true] {
        with_debug(|d, ide, app| {
            d.phase = Phase::Paused;
            let tree = d.ui.locals.unwrap();
            app[tree].items_mut().clear();
            if scope {
                d.locals_scopes(
                    ide,
                    app,
                    &[
                        Scope {
                            name: "Locals".into(),
                            reference: 0,
                            expensive: false,
                            named_variables: Some(0),
                            indexed_variables: Some(0),
                        },
                        Scope {
                            name: "Registers".into(),
                            reference: 200,
                            expensive: false,
                            named_variables: None,
                            indexed_variables: None,
                        },
                    ],
                );
            } else {
                d.locals_variables(ide, app, None, &[variable("unknown", 200)]);
            }
            let node = app[tree].items().roots()[0];
            let page = d.ui.pages[&(Pane::Locals, node)];
            assert_eq!(page.total, None);
            let tag = d.tag(Tag::Page {
                pane: Pane::Locals,
                epoch: d.epoch,
                node,
                page,
            });
            d.variables_arrived(
                ide,
                app,
                tag,
                (0..101).map(|i| variable(&format!("[{i}]"), 0)).collect(),
            );
            assert!(app[tree].items().get(node).unwrap().children().is_empty());
            assert!(app[tree].items().get(node).unwrap().lazy);
            let tag = d.tag(Tag::Page {
                pane: Pane::Locals,
                epoch: d.epoch,
                node,
                page,
            });
            d.variables_arrived(
                ide,
                app,
                tag,
                (0..100).map(|i| variable(&format!("[{i}]"), 0)).collect(),
            );
            let children = app[tree].items().get(node).unwrap().children();
            assert_eq!(children.len(), 101);
            let next = *children.last().unwrap();
            assert_eq!(
                app[tree].items().get(next).unwrap().text,
                "children [100..199] (total unknown)"
            );
            let page = d.ui.pages[&(Pane::Locals, next)];
            assert_eq!(page.start, 100);
            let tag = d.tag(Tag::Page {
                pane: Pane::Locals,
                epoch: d.epoch,
                node: next,
                page,
            });
            d.variables_arrived(ide, app, tag, vec![variable("[100]", 0)]);
            assert_eq!(
                app[tree].items().get(node).unwrap().children().len(),
                101,
                "a short page ends unknown-count paging"
            );
            assert_eq!(app[tree].items().get(next).unwrap().children().len(), 1);
        });
    }
}

#[test]
fn assignment_discards_old_page_but_native_expansion_can_retry() {
    for failure in [false, true] {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let (tree, node, other) =
            features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |d, ide, app| {
                d.phase = Phase::Paused;
                d.session = Some(paging_session(crate::debug::fake::client(Box::new(|| {}))));
                let tree = d.ui.locals.unwrap();
                app[tree].items_mut().clear();
                d.locals_variables(
                    ide,
                    app,
                    None,
                    &[variable("collection", 200), variable("other", 0)],
                );
                (
                    tree,
                    app[tree].items().roots()[0],
                    app[tree].items().roots()[1],
                )
            })
            .unwrap();
        app.with_taken_as::<TreeView, _>(tree, |app, tree| tree.set_expanded(app, node, true));
        let old_tag =
            features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |d, ide, app| {
                let tag = *d
                    .tags
                    .iter()
                    .find(|(_, t)| matches!(t, Tag::Page { node: n, .. } if *n == node))
                    .unwrap()
                    .0;
                assert!(!app[tree].items().get(node).unwrap().lazy);
                let assignment = d.tag(Tag::SetValue {
                    pane: Pane::Locals,
                    node: other,
                    name: "other".into(),
                    type_name: None,
                    old: "other = old".into(),
                });
                d.value_set(ide, app, assignment, Ok(variable("other", 0)));
                if failure {
                    d.paging_variables_failed(ide, app, tag, "old failure");
                } else {
                    d.variables_arrived(ide, app, tag, vec![variable("stale", 0)]);
                }
                let row = app[tree].items().get(node).unwrap();
                assert!(row.children().is_empty());
                assert!(
                    row.lazy,
                    "a surviving container needs its native retry expander after epoch rejection"
                );
                tag
            })
            .unwrap();
        app.with_taken_as::<TreeView, _>(tree, |app, tree| tree.set_expanded(app, node, true));
        features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |d, ide, app| {
            let tag = *d
                .tags
                .iter()
                .find(|(_, t)| matches!(t, Tag::Page { node: n, .. } if *n == node))
                .unwrap()
                .0;
            assert_ne!(tag, old_tag);
            d.variables_arrived(ide, app, tag, vec![variable("fresh", 0)]);
            let child = app[tree].items().get(node).unwrap().children()[0];
            assert!(
                app[tree]
                    .items()
                    .get(child)
                    .unwrap()
                    .text
                    .starts_with("fresh =")
            );
        })
        .unwrap();
    }
}

#[test]
fn failed_watch_discards_cached_reference_and_pending_pages() {
    with_debug(|d, ide, app| {
        d.phase = Phase::Paused;
        d.state.watches = vec!["collection".into()];
        d.refresh_watches(ide, app);
        let mut collection = variable("collection", 200);
        collection.named_variables = Some(0);
        collection.indexed_variables = Some(1000);
        d.watch_value(ide, app, 0, Ok(collection));
        let tree = d.ui.watches.unwrap();
        let node = app[tree].items().roots()[0];
        let range = app[tree].items().get(node).unwrap().children()[0];
        let page = d.ui.pages[&(Pane::Watches, range)];
        let tag = d.tag(Tag::Page {
            pane: Pane::Watches,
            epoch: d.epoch,
            node: range,
            page,
        });
        d.watch_value(ide, app, 0, Err("out of scope".into()));
        assert!(!d.ui.watch_vars.contains_key(&node));
        assert!(!d.ui.pages.contains_key(&(Pane::Watches, node)));
        assert!(!d.ui.pages.contains_key(&(Pane::Watches, range)));
        assert!(!d.ui.loaded_pages.contains(&(Pane::Watches, node)));
        assert!(!d.tags.contains_key(&tag));
        app[tree].set_selected(Some(node));
        ide.show_page(app, PAGE_WATCHES);
        let before = d.next_tag;
        d.visualize_selected(ide, app);
        assert_eq!(
            d.next_tag, before,
            "an error row must not request stale visualization data"
        );
        d.variables_arrived(ide, app, tag, vec![variable("stale", 0)]);
        assert!(app[tree].items().get(node).unwrap().children().is_empty());
    });
}

fn wait_event(
    session: &mut crate::debug::DebugSession,
    wanted: impl Fn(&SessionEvent) -> bool,
) -> SessionEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = session.poll().into_iter().find(|e| wanted(e)) {
            return event;
        }
        assert!(Instant::now() < deadline, "adapter event timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn large_lazy_first_scope_arms_saved_watchpoint_and_continues_hidden_stop() {
    with_debug(|d, ide, app| {
        let (requests, output) = std::io::pipe().unwrap();
        let (input, mut responses) = std::io::pipe().unwrap();
        let mut session = paging_session(crate::debug::dap::DapClient::connect(
            input,
            output,
            Box::new(|| {}),
        ));
        let mut requests = BufReader::new(requests);
        let initialize = crate::debug::dap::read_message(&mut requests)
            .unwrap()
            .unwrap();
        responses.write_all(&crate::debug::dap::encode(&json!({"type":"response", "request_seq":initialize["seq"], "command":"initialize", "success":true, "body":{"supportsDataBreakpoints":true}}))).unwrap();
        responses.write_all(&crate::debug::dap::encode(&json!({"type":"event", "event":"stopped", "body":{"threadId":1,"reason":"function breakpoint","hitBreakpointIds":[7]}}))).unwrap();
        let stopped = wait_event(&mut session, |e| matches!(e, SessionEvent::Stopped { .. }));
        for command in ["launch", "threads", "stackTrace"] {
            assert_eq!(
                crate::debug::dap::read_message(&mut requests)
                    .unwrap()
                    .unwrap()["command"],
                command
            );
        }
        d.session = Some(session);
        d.arming_ids = vec![7];
        d.handle(ide, app, stopped);
        assert!(d.arm_continue);
        d.frames = vec![StackFrame {
            id: 1000,
            can_restart: None,
            name: "main".into(),
            path: None,
            line: 1,
            column: 1,
            instruction_pointer: None,
        }];
        d.data_bps = vec![DataBp {
            id: DATA_IDS,
            name: "x".into(),
            function: Some("main".into()),
            description: String::new(),
            data_id: String::new(),
            enabled: true,
            verified: None,
            message: None,
        }];
        d.fill_scopes(
            ide,
            app,
            vec![Scope {
                name: "Locals".into(),
                reference: 200,
                expensive: false,
                named_variables: Some(2),
                indexed_variables: Some(10_000),
            }],
        );
        assert_eq!(
            d.arm_pending, 1,
            "lazy presentation must not delay saved breakpoint arming"
        );
        assert!(
            !d.tags
                .values()
                .any(|tag| matches!(tag, Tag::Scope { .. } | Tag::Page { .. }))
        );
        let info = crate::debug::dap::read_message(&mut requests)
            .unwrap()
            .unwrap();
        assert_eq!(info["command"], "dataBreakpointInfo");
        assert_eq!(info["arguments"]["name"], "x");
        assert_eq!(info["arguments"]["frameId"], 1000);
        assert_eq!(info["arguments"]["variablesReference"], Value::Null);
        responses.write_all(&crate::debug::dap::encode(&json!({"type":"response", "request_seq":info["seq"], "command":"dataBreakpointInfo", "success":true, "body":{"dataId":"watch-x","description":"x","accessTypes":["write"]}}))).unwrap();
        let event = wait_event(d.session.as_mut().unwrap(), |e| {
            matches!(e, SessionEvent::DataBreakpointInfo { .. })
        });
        d.handle(ide, app, event);
        let set = crate::debug::dap::read_message(&mut requests)
            .unwrap()
            .unwrap();
        assert_eq!(set["command"], "setDataBreakpoints");
        assert_eq!(set["arguments"]["breakpoints"][0]["dataId"], "watch-x");
        let resume = crate::debug::dap::read_message(&mut requests)
            .unwrap()
            .unwrap();
        assert_eq!(resume["command"], "continue");
        assert_eq!(resume["arguments"]["threadId"], 1);
        assert_eq!(d.phase, Phase::Running);
        assert!(!d.arm_continue);
        assert_eq!(d.arm_pending, 0);
        responses.write_all(&crate::debug::dap::encode(&json!({"type":"response", "request_seq":set["seq"], "command":"setDataBreakpoints", "success":true, "body":{"breakpoints":[{"verified":true,"id":500}]}}))).unwrap();
        let event = wait_event(d.session.as_mut().unwrap(), |e| {
            matches!(e, SessionEvent::DataBreakpointsSet(_))
        });
        d.handle(ide, app, event);
        assert_eq!(d.data_bps[0].verified, Some(true));
    });
}
