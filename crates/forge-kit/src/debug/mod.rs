//! The debugger's logic, UI agnostic: a Debug Adapter Protocol client
//! ([`dap`]), sessions on top of it ([`session`]), finding adapters
//! ([`adapters`]: lldb-dap, CodeLLDB, `gdb -i dap`), breakpoints and
//! watches kept per project ([`breakpoints`]), the processes to attach to
//! ([`processes`]) and a scripted adapter for tests ([`fake`]).
//!
//! What a language needs (which adapters, the launch arguments, the
//! panic breakpoint, the build with debug information) is its
//! [`crate::lang::debug::DebugSupport`].  The IDE side is the Debug
//! feature (`designer/ide/features/debug.rs`).

pub mod adapters;
pub mod breakpoints;
pub mod dap;
pub mod fake;
mod fake_variables;
pub mod install;
pub mod processes;
pub mod session;
pub mod views;

pub use adapters::{Adapter, AdapterKind};
pub use breakpoints::{
    Breakpoint, Breakpoints, DebugState, ExceptionSetting, FunctionBp, SourceBreakpoint,
};
pub use session::{
    DataBreakpoint, DebugSession, ExceptionFilter, FunctionBreakpoint, SessionConfig, SessionEvent,
    SessionState, StackFrame, Variable,
};

use std::cell::RefCell;

/// Makes the client of a session instead of starting its adapter (tests).
pub type ClientFactory = fn(&SessionConfig, Box<dyn Fn() + Send + Sync>) -> dap::DapClient;

thread_local! {
    static CLIENT_FACTORY: RefCell<Option<ClientFactory>> = const { RefCell::new(None) };
}

/// Sessions started on this thread from now on talk to the client `f`
/// makes (`None`: the real adapters again).
pub fn set_client_factory(f: Option<ClientFactory>) {
    CLIENT_FACTORY.with(|c| *c.borrow_mut() = f);
}

/// The client factory set with [`set_client_factory`].
pub fn client_factory() -> Option<ClientFactory> {
    CLIENT_FACTORY.with(|c| *c.borrow())
}

/// Starts a session: through the factory when one is set, else by
/// starting the adapter.
pub fn start_session(
    config: SessionConfig,
    breakpoints: Vec<(std::path::PathBuf, Vec<SourceBreakpoint>)>,
    notify: Box<dyn Fn() + Send + Sync>,
) -> std::io::Result<DebugSession> {
    match client_factory() {
        Some(f) => {
            let client = f(&config, notify);
            Ok(DebugSession::with_client(client, config, breakpoints))
        }
        None => DebugSession::start(config, breakpoints, notify),
    }
}

/// The expression under `col` of `line` for hover evaluation: an
/// identifier with the field accesses before it (`self.items.len` on
/// `len`, `p.x` on `x`); `None` on anything else.
pub fn expression_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    if col >= chars.len() || !ident(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && ident(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col;
    while end < chars.len() && ident(chars[end]) {
        end += 1;
    }
    // Field accesses before it: `a.b.` (not `..`, not a number's `1.`).
    while start >= 2
        && chars[start - 1] == '.'
        && ident(chars[start - 2])
        && (start < 3 || chars[start - 3] != '.')
    {
        let mut s = start - 1;
        while s > 0 && ident(chars[s - 1]) {
            s -= 1;
        }
        start = s;
    }
    let expr: String = chars[start..end].iter().collect();
    let first = expr.chars().next()?;
    if first.is_ascii_digit() || is_keyword(&expr) {
        return None;
    }
    Some(expr)
}

fn is_keyword(w: &str) -> bool {
    matches!(
        w,
        "fn" | "let"
            | "mut"
            | "pub"
            | "use"
            | "mod"
            | "impl"
            | "struct"
            | "enum"
            | "trait"
            | "for"
            | "in"
            | "if"
            | "else"
            | "match"
            | "while"
            | "loop"
            | "return"
            | "break"
            | "continue"
            | "as"
            | "const"
            | "static"
            | "where"
            | "type"
            | "move"
            | "ref"
            | "true"
            | "false"
            | "proc"
            | "var"
            | "func"
            | "test"
            | "try"
            | "defer"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn hover_expressions() {
        let l = "    let n = self.items.len() + count;";
        assert_eq!(
            expression_at(l, l.find("len").unwrap() + 1).as_deref(),
            Some("self.items.len")
        );
        assert_eq!(
            expression_at(l, l.find("items").unwrap()).as_deref(),
            Some("self.items")
        );
        assert_eq!(
            expression_at(l, l.find("count").unwrap() + 2).as_deref(),
            Some("count")
        );
        assert_eq!(expression_at(l, l.find("let").unwrap()), None);
        assert_eq!(expression_at(l, l.find('=').unwrap()), None);
        assert_eq!(expression_at("x = 1.5", 4), None);
        assert_eq!(expression_at("for i in 0..n {", 12).as_deref(), Some("n"));
    }

    pub(super) fn config(source: &Path) -> SessionConfig {
        SessionConfig {
            adapter: Adapter {
                kind: AdapterKind::LldbDap,
                program: PathBuf::from("fake"),
                args: Vec::new(),
            },
            attach: false,
            arguments: serde_json::json!({ "program": "fake", "source": source.to_string_lossy() }),
            cwd: None,
            function_breakpoints: vec!["rust_panic".into()],
            exception_filters: Vec::new(),
            path_map: None,
            exception_options: Vec::new(),
            user_function_breakpoints: Vec::new(),
        }
    }

    #[test]
    fn bounded_large_collection_pages_and_named_fields_reach_the_adapter() {
        let mut s = DebugSession::with_client(
            fake::client(Box::new(|| {})),
            config(Path::new("/p/main.rs")),
            Vec::new(),
        );
        let mut seen = Vec::new();
        s.evaluate("large", None, "watch", 70);
        let SessionEvent::Evaluated { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Evaluated { tag: 70, .. })
        }) else {
            unreachable!()
        };
        let value = result.unwrap();
        assert_eq!(
            (value.named_variables, value.indexed_variables),
            (Some(2), Some(10_000))
        );
        s.variables(value.reference, 71);
        assert!(matches!(
            wait(&mut s, &mut seen, |e| matches!(
                e,
                SessionEvent::VariablesFailed { tag: 71, .. }
            )),
            SessionEvent::VariablesFailed { .. }
        ));
        for (tag, filter, start, count, first, last) in [
            (72, "indexed", 0, 100, "[0]", "[99]"),
            (73, "indexed", 9900, 100, "[9900]", "[9999]"),
            (74, "named", 0, 2, "length", "kind"),
        ] {
            s.variables_page(value.reference, Some(filter), start, count, tag);
            let SessionEvent::Variables { variables, .. } = wait(
                &mut s,
                &mut seen,
                |e| matches!(e, SessionEvent::Variables { tag: t, .. } if *t == tag),
            ) else {
                unreachable!()
            };
            assert_eq!(variables.len(), usize::try_from(count).unwrap());
            assert_eq!(variables.first().unwrap().name, first);
            assert_eq!(variables.last().unwrap().name, last);
        }
    }

    /// Polls until `want` matches an event (or 5 s pass).
    fn wait(
        s: &mut DebugSession,
        seen: &mut Vec<SessionEvent>,
        want: impl Fn(&SessionEvent) -> bool,
    ) -> SessionEvent {
        let t = Instant::now();
        loop {
            for e in s.poll() {
                seen.push(e);
            }
            if let Some(e) = seen.iter().find(|e| want(e)).cloned() {
                seen.retain(|x| *x != e);
                return e;
            }
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "timed out; seen {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn source_breakpoint(line: usize) -> SourceBreakpoint {
        SourceBreakpoint {
            line,
            condition: None,
            hit_condition: None,
            log_message: None,
        }
    }

    #[test]
    fn breakpoints_the_adapter_refuses_are_unverified_with_its_message() {
        let src = PathBuf::from("/p/src/main.rs");
        let mut cfg = config(&src);
        cfg.user_function_breakpoints = vec![session::FunctionBreakpoint {
            name: "helper".into(),
            condition: None,
            hit_condition: None,
        }];
        let bps = vec![(
            src.clone(),
            vec![source_breakpoint(3), source_breakpoint(5)],
        )];
        let start = |cfg: &SessionConfig, refuses: Vec<&'static str>| {
            let limits = fake::Limits {
                refuses,
                ..Default::default()
            };
            let client = fake::client_with(limits, Box::new(|| {}));
            DebugSession::with_client(client, cfg.clone(), bps.clone())
        };
        let shown = |s: &mut DebugSession, seen: &mut Vec<SessionEvent>, command: &str| {
            wait(
                s,
                seen,
                |e| matches!(e, SessionEvent::Failed { command: c, message } if c == command && *message == format!("{command} refused")),
            );
        };
        let refused = |results: &[session::BreakpointResult], n: usize, command: &str| {
            assert_eq!(results.len(), n, "one per breakpoint of {command}");
            for r in results {
                assert!(!r.verified);
                assert_eq!(
                    r.message.as_deref(),
                    Some(format!("{command} refused").as_str())
                );
            }
        };
        let mut s = start(&cfg, vec!["setBreakpoints", "setFunctionBreakpoints"]);
        let mut seen = Vec::new();
        let SessionEvent::BreakpointsSet { results, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::BreakpointsSet { .. })
        }) else {
            unreachable!()
        };
        refused(&results, 2, "setBreakpoints");
        shown(&mut s, &mut seen, "setBreakpoints");
        let SessionEvent::FunctionBreakpointsSet(results) = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::FunctionBreakpointsSet(_))
        }) else {
            unreachable!()
        };
        refused(&results, 1, "setFunctionBreakpoints");
        shown(&mut s, &mut seen, "setFunctionBreakpoints");
        s.stop();

        // Those set while the program is paused.
        cfg.user_function_breakpoints.clear();
        let mut s = start(
            &cfg,
            vec!["setDataBreakpoints", "setInstructionBreakpoints"],
        );
        let mut seen = Vec::new();
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        s.set_data_breakpoints(vec![session::DataBreakpoint {
            data_id: "x".into(),
            access_type: "write".into(),
            condition: None,
            hit_condition: None,
        }]);
        let SessionEvent::DataBreakpointsSet(results) = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::DataBreakpointsSet(_))
        }) else {
            unreachable!()
        };
        refused(&results, 1, "setDataBreakpoints");
        shown(&mut s, &mut seen, "setDataBreakpoints");
        s.set_instruction_breakpoints(&["0x140001000".into()]);
        let SessionEvent::InstructionBreakpointsSet(results) = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::InstructionBreakpointsSet(_))
        }) else {
            unreachable!()
        };
        refused(&results, 1, "setInstructionBreakpoints");
        shown(&mut s, &mut seen, "setInstructionBreakpoints");
        s.stop();
    }

    #[test]
    fn a_failed_stack_or_scopes_request_shows_the_adapters_message() {
        let src = PathBuf::from("/p/src/main.rs");
        let limits = fake::Limits {
            refuses: vec!["stackTrace", "scopes", "threads", "modules"],
            ..Default::default()
        };
        let bps = vec![(src.clone(), vec![source_breakpoint(3)])];
        let mut s = DebugSession::with_client(
            fake::client_with(limits, Box::new(|| {})),
            config(&src),
            bps,
        );
        let mut seen = Vec::new();
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        s.scopes(1000);
        s.modules();
        for command in ["threads", "stackTrace", "scopes", "modules"] {
            wait(
                &mut s,
                &mut seen,
                |e| matches!(e, SessionEvent::Failed { command: c, message } if c == command && *message == format!("{command} refused")),
            );
        }
        s.stop();
    }

    #[test]
    fn a_breakpoint_option_the_adapter_lacks_is_warned_about_once() {
        let src = PathBuf::from("/p/src/main.rs");
        let special = |line| SourceBreakpoint {
            line,
            condition: Some("x > 1".into()),
            hit_condition: Some("3".into()),
            log_message: Some("here".into()),
        };
        let warnings = |seen: &[SessionEvent]| -> Vec<String> {
            seen.iter()
                .filter_map(|e| match e {
                    SessionEvent::Output { category, text }
                        if category == "console" && text.contains("does not support") =>
                    {
                        Some(text.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        let run = |lacks: Vec<&'static str>| {
            let limits = fake::Limits {
                lacks,
                ..Default::default()
            };
            // It stops at line 8, so the second request finds it alive.
            let bps = vec![(
                src.clone(),
                vec![special(3), special(5), source_breakpoint(8)],
            )];
            let mut s = DebugSession::with_client(
                fake::client_with(limits, Box::new(|| {})),
                config(&src),
                bps,
            );
            let mut seen = Vec::new();
            let set = |e: &SessionEvent| matches!(e, SessionEvent::BreakpointsSet { .. });
            wait(&mut s, &mut seen, set);
            s.set_breakpoints(&src, vec![special(7)]);
            wait(&mut s, &mut seen, set);
            s.stop();
            warnings(&seen)
        };
        let all = run(vec![
            "supportsConditionalBreakpoints",
            "supportsHitConditionalBreakpoints",
            "supportsLogPoints",
        ]);
        assert_eq!(all.len(), 3, "{all:?}");
        for what in ["condition", "hit count", "log"] {
            assert!(all.iter().any(|w| w.contains(what)), "{what}: {all:?}");
        }
        assert_eq!(run(vec!["supportsLogPoints"]).len(), 1);
        assert_eq!(run(vec![]), Vec::<String>::new());
    }

    #[test]
    fn a_session_stops_steps_inspects_and_ends() {
        let src = PathBuf::from("/p/src/main.rs");
        let notified = Arc::new(AtomicUsize::new(0));
        let n = notified.clone();
        let client = fake::client(Box::new(move || {
            n.fetch_add(1, Ordering::Relaxed);
        }));
        let bps = vec![(
            src.clone(),
            vec![
                SourceBreakpoint {
                    line: 3,
                    condition: None,
                    hit_condition: None,
                    log_message: None,
                },
                SourceBreakpoint {
                    line: 5,
                    condition: None,
                    hit_condition: None,
                    log_message: Some("at five".into()),
                },
                SourceBreakpoint {
                    line: 8,
                    condition: None,
                    hit_condition: None,
                    log_message: None,
                },
            ],
        )];
        let mut s = DebugSession::with_client(client, config(&src), bps);
        let mut seen = Vec::new();
        let set = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::BreakpointsSet { .. })
        });
        let SessionEvent::BreakpointsSet { path, results } = set else {
            unreachable!()
        };
        assert_eq!(path, src);
        assert_eq!(results.len(), 3);
        assert!(results.iter().all(|r| r.verified));
        wait(&mut s, &mut seen, |e| *e == SessionEvent::Started);
        wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Output { text, .. } if text == "hello\n"),
        );
        let stop = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        assert!(
            matches!(stop, SessionEvent::Stopped { thread_id: Some(1), ref reason, .. } if reason == "breakpoint")
        );
        assert_eq!(s.state(), SessionState::Stopped);
        let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(
            (
                frames[0].name.as_str(),
                frames[0].line,
                frames[0].path.clone()
            ),
            ("fake::main", 3, Some(src.clone()))
        );
        assert_eq!(frames[1].path, None);
        // Scopes, locals, children.
        s.scopes(frames[0].id);
        let SessionEvent::Scopes { scopes, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Scopes { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(
            (scopes[0].named_variables, scopes[0].indexed_variables),
            (Some(2), Some(0))
        );
        s.variables(scopes[0].reference, 7);
        let SessionEvent::Variables { tag, variables } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Variables { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(tag, 7);
        assert_eq!(
            variables
                .iter()
                .map(|v| format!("{} = {}", v.name, v.value))
                .collect::<Vec<_>>(),
            ["x = 42", "v = Vec(3)"]
        );
        assert_eq!(variables[0].type_name.as_deref(), Some("i32"));
        s.variables(variables[1].reference, 8);
        let SessionEvent::Variables { variables, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Variables { tag: 8, .. })
        }) else {
            unreachable!()
        };
        assert_eq!(variables.len(), 3);
        // Evaluate: a value, an error.
        s.evaluate("x + 1", Some(1000), "watch", 1);
        s.evaluate("nope", Some(1000), "hover", 2);
        let SessionEvent::Evaluated { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Evaluated { tag: 1, .. })
        }) else {
            unreachable!()
        };
        assert_eq!(result.unwrap().value, "43");
        let SessionEvent::Evaluated { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Evaluated { tag: 2, .. })
        }) else {
            unreachable!()
        };
        assert!(result.unwrap_err().contains("nope"));
        // Step over: the next line.
        s.step_over(None);
        wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Stopped { reason, .. } if reason == "step"),
        );
        let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(frames[0].line, 4);
        // Continue: the logpoint logs, the next breakpoint stops.
        s.continue_(None);
        wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Output { text, .. } if text == "at five\n"),
        );
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(frames[0].line, 8);
        // Breakpoints changed while stopped are sent at once.
        s.set_breakpoints(&src, vec![]);
        wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::BreakpointsSet { results, .. } if results.is_empty()),
        );
        // Continue to the end.
        s.continue_(None);
        wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Output { category, text } if category == "stdout" && text == "bye\n"),
        );
        assert_eq!(
            wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Exited(_))),
            SessionEvent::Exited(Some(0))
        );
        let end = wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Ended(_)));
        assert_eq!(
            end,
            SessionEvent::Ended("the program exited with code 0".into())
        );
        assert_eq!(s.state(), SessionState::Ended);
        assert!(
            notified.load(Ordering::Relaxed) > 0,
            "the notify callback fired"
        );
    }

    #[test]
    fn reverse_execution_returns_to_previous_source_lines() {
        let src = PathBuf::from("/p/src/main.rs");
        let bps = vec![(
            src.clone(),
            vec![SourceBreakpoint {
                line: 4,
                condition: None,
                hit_condition: None,
                log_message: None,
            }],
        )];
        let mut s = DebugSession::with_client(fake::client(Box::new(|| {})), config(&src), bps);
        let mut seen = Vec::new();
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        });
        assert!(s.supports("supportsStepBack"));
        for (command, line) in [
            ("next", 5),
            ("stepBack", 4),
            ("next", 5),
            ("reverseContinue", 4),
        ] {
            match command {
                "next" => s.step_over(Some(1)),
                "stepBack" => assert!(s.step_back(Some(1), false)),
                _ => assert!(s.reverse_continue(Some(1))),
            }
            wait(&mut s, &mut seen, |e| {
                matches!(e, SessionEvent::Stopped { .. })
            });
            let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
                matches!(e, SessionEvent::Stack { .. })
            }) else {
                unreachable!()
            };
            assert_eq!(frames[0].line, line);
        }
        assert!(s.restart_frame(1000));
        let stop = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        assert!(matches!(stop, SessionEvent::Stopped { reason, .. } if reason == "restart"));
        let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(frames[0].line, 1);
        s.stop();
    }

    #[test]
    fn a_stopped_session_runs_goto_set_variable_modules_disassembly_memory_completions_and_data_breakpoints()
     {
        let src = PathBuf::from("/p/src/main.rs");
        let bps = vec![(
            src.clone(),
            vec![SourceBreakpoint {
                line: 3,
                condition: None,
                hit_condition: None,
                log_message: None,
            }],
        )];
        let mut cfg = config(&src);
        cfg.user_function_breakpoints = vec![session::FunctionBreakpoint {
            name: "fake::helper".into(),
            condition: Some("n > 1".into()),
            hit_condition: None,
        }];
        cfg.exception_options = vec![("cpp_throw".into(), Some("std::bad_alloc".into()))];
        let mut s = DebugSession::with_client(fake::client(Box::new(|| {})), cfg, bps);
        let mut seen = Vec::new();
        wait(&mut s, &mut seen, |e| *e == SessionEvent::Capabilities);
        assert!(s.supports("supportsGotoTargetsRequest") && s.supports("supportsDataBreakpoints"));
        assert_eq!(
            s.exception_filters()
                .iter()
                .map(|f| f.filter.as_str())
                .collect::<Vec<_>>(),
            ["rust_panic", "cpp_throw"]
        );
        assert!(s.exception_filters()[1].supports_condition);
        // The user's function breakpoint stops first; the panic one is not
        // reported as the user's.
        let SessionEvent::FunctionBreakpointsSet(set) = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::FunctionBreakpointsSet(_))
        }) else {
            unreachable!()
        };
        assert_eq!(set.len(), 1);
        assert!(
            matches!(wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::ModuleChanged { .. })), SessionEvent::ModuleChanged { ref module, .. } if module.name == "fake.exe")
        );
        let stop = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        assert!(
            matches!(stop, SessionEvent::Stopped { ref reason, .. } if reason == "function breakpoint"),
            "{stop:?}"
        );
        let SessionEvent::Stack { frames, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stack { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(
            frames[0].instruction_pointer.as_deref(),
            Some("0x140001000")
        );
        // Set Next Statement.
        s.goto_targets(&src, 5, 1);
        let SessionEvent::GotoTargets { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::GotoTargets { .. })
        }) else {
            unreachable!()
        };
        let t = result.unwrap();
        assert_eq!((t[0].id, t[0].line), (5, 5));
        s.goto(None, t[0].id);
        wait(&mut s, &mut seen, |e| *e == SessionEvent::Moved);
        let SessionEvent::Stack { frames, .. } = wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Stack { frames, .. } if frames[0].line == 5),
        ) else {
            unreachable!()
        };
        assert_eq!(frames[0].line, 5);
        // setVariable / setExpression.
        s.set_variable(100, "x", "7", 2);
        let SessionEvent::VariableSet { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::VariableSet { tag: 2, .. })
        }) else {
            unreachable!()
        };
        assert_eq!(result.unwrap().value, "7");
        s.set_expression("x", "nope", None, 3);
        let SessionEvent::VariableSet { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::VariableSet { tag: 3, .. })
        }) else {
            unreachable!()
        };
        assert!(result.unwrap_err().contains("cannot assign"));
        s.evaluate("x", None, "watch", 4);
        let SessionEvent::Evaluated { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Evaluated { tag: 4, .. })
        }) else {
            unreachable!()
        };
        assert_eq!(result.unwrap().value, "7");
        // Modules, disassembly, memory, completions.
        s.modules();
        let SessionEvent::Modules(m) =
            wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Modules(_)))
        else {
            unreachable!()
        };
        assert_eq!(m[0].symbol_status.as_deref(), Some("Symbols loaded."));
        s.disassemble("0x140001040", 0, -2, 6, 5);
        let SessionEvent::Disassembly { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Disassembly { .. })
        }) else {
            unreachable!()
        };
        let ins = result.unwrap();
        assert_eq!(ins.len(), 6);
        assert_eq!(ins[2].address_value(), Some(0x1_4000_1040));
        assert_eq!(
            (
                ins[2].line,
                ins[2].symbol.as_deref(),
                ins[2].bytes.as_deref()
            ),
            (Some(5), Some("fake::main"), Some("90 90 90 90"))
        );
        s.read_memory("0x2000", 0, 16, 6);
        let SessionEvent::Memory { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Memory { .. })
        }) else {
            unreachable!()
        };
        let block = result.unwrap();
        assert_eq!(
            (block.address, &block.data[..14]),
            (0x2000, &b"Hello, memory!"[..])
        );
        s.completions("v", 1, None, 7);
        let SessionEvent::Completions { items, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Completions { .. })
        }) else {
            unreachable!()
        };
        assert_eq!(
            items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            ["v", "vec_len"]
        );
        // A data breakpoint: x changes on the next Continue.
        s.data_breakpoint_info(Some(100), "x", None, 8);
        let SessionEvent::DataBreakpointInfo { result, .. } = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::DataBreakpointInfo { .. })
        }) else {
            unreachable!()
        };
        let id = result.unwrap().data_id.unwrap();
        s.set_data_breakpoints(vec![session::DataBreakpoint {
            data_id: id,
            access_type: "write".into(),
            condition: None,
            hit_condition: None,
        }]);
        let SessionEvent::DataBreakpointsSet(r) = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::DataBreakpointsSet(_))
        }) else {
            unreachable!()
        };
        assert!(r[0].verified);
        seen.clear();
        s.continue_(None);
        let stop = wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        assert!(
            matches!(stop, SessionEvent::Stopped { ref reason, .. } if reason == "data breakpoint"),
            "{stop:?}"
        );
        // By instruction: the same line, the next address.
        s.step_instruction("next", None);
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        let SessionEvent::Stack { frames, .. } = wait(
            &mut s,
            &mut seen,
            |e| matches!(e, SessionEvent::Stack { frames, .. } if frames[0].instruction_pointer.as_deref() == Some("0x140001054")),
        ) else {
            unreachable!()
        };
        assert_eq!(frames[0].line, 6);
        s.stop();
        wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Ended(_)));
        assert_eq!(
            session::base64_decode(&session::base64_encode(b"any carnal pleas")).unwrap(),
            b"any carnal pleas"
        );
        assert_eq!(session::base64_decode("aGk=").unwrap(), b"hi");
    }

    #[test]
    fn a_session_without_breakpoints_runs_to_the_end() {
        let src = PathBuf::from("/p/src/main.rs");
        let mut s =
            DebugSession::with_client(fake::client(Box::new(|| {})), config(&src), Vec::new());
        let mut seen = Vec::new();
        wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Ended(_)));
        assert_eq!(s.state(), SessionState::Ended);
    }

    #[test]
    fn stop_disconnects_a_stopped_session() {
        let mut seen = Vec::new();
        let src2 = PathBuf::from("/p/src/lib.rs");
        let bps = vec![(
            src2.clone(),
            vec![SourceBreakpoint {
                line: 2,
                condition: None,
                hit_condition: None,
                log_message: None,
            }],
        )];
        let mut s = DebugSession::with_client(fake::client(Box::new(|| {})), config(&src2), bps);
        wait(&mut s, &mut seen, |e| {
            matches!(e, SessionEvent::Stopped { .. })
        });
        s.stop();
        wait(&mut s, &mut seen, |e| matches!(e, SessionEvent::Ended(_)));
        assert_eq!(s.state(), SessionState::Ended);
    }
}
