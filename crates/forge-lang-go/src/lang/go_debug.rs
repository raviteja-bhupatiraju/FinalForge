//! Debugging Go with Delve's DAP server (`dlv dap`, on a local TCP port).
//!
//! * Launch: the program is built first with `-gcflags=all=-N -l` (no
//!   optimization, no inlining, so every variable is visible) into
//!   `bin/debug/`, then Delve runs it (`mode: exec`).  A folder as the
//!   program starts Delve's own `mode: debug` (it builds and runs the
//!   package).  Debug Test builds the package's test binary the same way
//!   ([`super::go_tests`]) and execs it with `-test.run`.
//! * Attach: `mode: local` to a process id.
//! * Goroutines are Delve's DAP threads: the Threads pane lists them (the
//!   system ones hidden), the Call Stack is the stopped goroutine's.
//! * Break on Panic: Delve's exception filters `unrecovered-panic` and
//!   `runtime-fatal-throw`.
//! * Conditional breakpoints, hit counts and log points are Delve's.

use std::path::Path;

use serde_json::{Value, json};

use crate::debug::AdapterKind;
use crate::designer::build::{Job, start_steps};
use crate::lang::BuildCallback;
use crate::lang::debug::{DebugSupport, LaunchSpec};

pub struct GoDebug;

impl DebugSupport for GoDebug {
    fn locate_adapter(&self, kind: AdapterKind, configured: &str) -> Option<std::path::PathBuf> {
        (kind == AdapterKind::DelveDap)
            .then(|| super::go::find_tool("dlv", configured))
            .flatten()
    }
    fn adapters(&self) -> Vec<AdapterKind> {
        vec![AdapterKind::DelveDap]
    }

    /// The build with the debugger's flags (`bin/debug/<name>`).
    fn debug_build(
        &self,
        dir: &Path,
        program: &Path,
        on_event: BuildCallback,
    ) -> Result<Job, BuildCallback> {
        let (steps, exe) = crate::lang::go_forms::build_steps(dir, program, false, true)
            .unwrap_or_else(|| crate::lang::go::build_steps(dir, program, false, true));
        if exe.is_none() {
            // No main package: nothing to run (the normal build will say so).
            return Err(on_event);
        }
        Ok(start_steps(steps, exe, on_event))
    }

    /// Delve's own exception filters: an unrecovered panic and a fatal
    /// `throw` (a deadlock, a concurrent map write).  No function
    /// breakpoint is needed.
    fn panic_filters(&self, _adapter: AdapterKind) -> &'static [&'static str] {
        &["unrecovered-panic", "runtime-fatal-throw"]
    }

    /// Frames of the Go runtime (and the standard library's scheduler)
    /// that have no source on this machine.
    fn library_frame(&self, name: &str, _line: usize) -> Option<&'static str> {
        (name.starts_with("runtime.") && !name.starts_with("runtime.main"))
            .then_some(crate::lang::debug::EXTERNAL_CODE)
    }

    fn launch_arguments(&self, adapter: AdapterKind, spec: &LaunchSpec) -> Value {
        let mut v = crate::lang::debug::generic_launch(adapter, spec);
        if adapter == AdapterKind::DelveDap {
            if spec.program.is_dir() {
                // Delve builds and runs the package itself.
                v["mode"] = json!("debug");
                let s = crate::lang::go::settings();
                let mut flags: Vec<String> = Vec::new();
                if !s.tags.trim().is_empty() {
                    flags.push(format!(
                        "-tags={}",
                        s.tags
                            .split([',', ' '])
                            .filter(|t| !t.is_empty())
                            .collect::<Vec<_>>()
                            .join(",")
                    ));
                }
                if !flags.is_empty() {
                    v["buildFlags"] = json!(flags.join(" "));
                }
            }
            v["stackTraceDepth"] = json!(50);
            v["hideSystemGoroutines"] = json!(true);
            v["showGlobalVariables"] = json!(false);
        }
        v
    }

    fn attach_arguments(&self, adapter: AdapterKind, pid: u32, program: Option<&Path>) -> Value {
        if adapter == AdapterKind::DelveDap {
            let mut v = json!({ "request": "attach", "mode": "local", "processId": pid });
            if let Some(p) = program {
                v["program"] = json!(p.to_string_lossy());
            }
            return v;
        }
        json!({ "pid": pid })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn go_is_debugged_with_delve() {
        crate::register();
        let d = crate::lang::by_id("go")
            .and_then(|l| l.debug())
            .expect("go debugs");
        assert_eq!(d.adapters(), vec![AdapterKind::DelveDap]);
        let spec = LaunchSpec {
            program: PathBuf::from("/p/bin/debug/p"),
            args: vec!["-n".into(), "3".into()],
            cwd: PathBuf::from("/p"),
            env: vec![("K".into(), "V".into())],
            stop_on_entry: true,
        };
        let a = d.launch_arguments(AdapterKind::DelveDap, &spec);
        assert_eq!(
            (a["request"].clone(), a["mode"].clone()),
            (json!("launch"), json!("exec"))
        );
        assert_eq!(a["env"]["K"], "V");
        assert_eq!(a["args"], json!(["-n", "3"]));
        assert_eq!(a["stopOnEntry"], true);
        let at = d.attach_arguments(AdapterKind::DelveDap, 42, None);
        assert_eq!(
            (at["mode"].clone(), at["processId"].clone()),
            (json!("local"), json!(42))
        );
        assert_eq!(AdapterKind::by_id("dlv"), Some(AdapterKind::DelveDap));
        assert_eq!(
            AdapterKind::DelveDap.listen_args(5),
            Some(vec!["--listen=127.0.0.1:5".to_string()])
        );
        assert_eq!(
            d.library_frame("runtime.goexit", 1),
            Some(crate::lang::debug::EXTERNAL_CODE)
        );
        assert_eq!(d.library_frame("main.main", 1), None);
        assert!(
            d.panic_filters(AdapterKind::DelveDap)
                .contains(&"unrecovered-panic")
        );
    }
}
