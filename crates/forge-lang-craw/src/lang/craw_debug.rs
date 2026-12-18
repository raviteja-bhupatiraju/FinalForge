//! Debugging Craw: `craw dap` (a debug adapter over stdio) runs the
//! program in Craw's interpreter, so there is nothing to compile: the
//! "build" only finds the project's entry file, which is what the adapter
//! launches (`launch {program}`).  Breakpoints snap to the next
//! statement; the adapter steps, shows the stack, variables (class
//! instances expand into their properties, fields and events) and
//! evaluates expressions.  It cannot pause a running program or set
//! variables, and does not stop in generator bodies.

use std::path::Path;

use crate::debug::AdapterKind;
use crate::designer::build::{BuildStep, Job, start_steps};
use crate::lang::BuildCallback;
use crate::lang::debug::DebugSupport;

pub struct CrawDebug;

impl DebugSupport for CrawDebug {
    fn locate_adapter(&self, kind: AdapterKind, configured: &str) -> Option<std::path::PathBuf> {
        (kind == AdapterKind::CrawDap)
            .then(|| super::craw::find_dap(configured))
            .flatten()
            .map(|(program, _)| program)
    }
    fn adapters(&self) -> Vec<AdapterKind> {
        vec![AdapterKind::CrawDap]
    }

    /// No compile: the entry file is the program.
    fn debug_build(
        &self,
        dir: &Path,
        program: &Path,
        on_event: BuildCallback,
    ) -> Result<Job, BuildCallback> {
        let entry = super::craw::entry_for_build(dir);
        let status = match &entry {
            Some(e) => format!(
                "Debugging {} with the Craw interpreter (nothing to compile)",
                e.display()
            ),
            None => format!("Looking for the entry file of {}", dir.display()),
        };
        let found = entry.clone();
        let rust_interop = entry
            .as_ref()
            .is_some_and(|entry| super::craw_modes::requires_compilation(dir, entry));
        let supported = !rust_interop
            || super::craw::find_dap(&program.to_string_lossy()).is_some_and(|(dap, lead)| {
                super::craw_capabilities::supports_rust_interop(&dap, &lead)
            });
        let steps = vec![BuildStep::Work {
            status,
            work: Box::new(move || {
                if !supported {
                    return Err(super::craw_modes::RUST_INTEROP_NOTICE.to_string());
                }
                found.filter(|e| e.is_file()).map(|_| ()).ok_or_else(|| {
                    "no .craw entry file: add `entry = \"src/main.craw\"` to craw.toml".to_string()
                })
            }),
        }];
        Ok(start_steps(steps, entry, on_event))
    }

    /// Frames of the interpreter's own code have no source.
    fn library_frame(&self, _name: &str, _line: usize) -> Option<&'static str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn craw_is_debugged_with_craw_dap() {
        crate::register();
        let d = super::super::by_id("craw")
            .and_then(|l| l.debug())
            .expect("craw debugs");
        assert_eq!(d.adapters(), vec![AdapterKind::CrawDap]);
        let spec = crate::lang::debug::LaunchSpec {
            program: "/p/src/main.craw".into(),
            args: vec![],
            cwd: "/p".into(),
            env: vec![],
            stop_on_entry: true,
        };
        let a = d.launch_arguments(AdapterKind::CrawDap, &spec);
        assert_eq!(a["program"], "/p/src/main.craw");
        assert_eq!(a["stopOnEntry"], true);
        assert_eq!(AdapterKind::by_id("craw-dap"), Some(AdapterKind::CrawDap));
    }
}
