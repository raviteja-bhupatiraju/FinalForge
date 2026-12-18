//! Debugging a program built on a remote workspace's target: GDB's DAP
//! interpreter runs there (`ssh host gdb --interpreter=dap`, `docker exec
//! -i ... gdb`), its stdio is the adapter's, and breakpoint and stack-frame
//! paths are translated by the workspace's path map.

use super::*;

impl DebugFeature {
    /// Debugs `exe` (a path on the target, built there) with GDB running on
    /// the target of workspace `ws`.
    pub fn launch_in_workspace(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        ws: &crate::remote::workspace::Workspace,
        exe: &str,
        dir: &Path,
        language: &'static dyn Language,
    ) {
        if self.is_active() {
            ide.set_status(app, "Stop debugging first (Shift+F5).");
            return;
        }
        let Some(support) = language.debug() else {
            ide.set_status(
                app,
                format!("Final Forge cannot debug {} programs yet.", language.name()),
            );
            return;
        };
        if support.source_launch().is_some() {
            ide.set_status(
                app,
                format!("{} debugging supports local launches.", language.name()),
            );
            return;
        }
        if let Some(probe) = crate::remote::workspace::probe()
            && !probe.has("gdb")
        {
            ide.set_status(
                app,
                format!(
                    "gdb is not installed on {}. {}",
                    ws.label(),
                    crate::remote::transport::install_hint("gdb")
                ),
            );
            return;
        }
        let map = ws.path_map();
        let dir_remote = map.remote(dir);
        // rustc's pretty printers from the target's toolchain (see `lang::rust::debug::gdb_args`).
        let script = "etc=\"$(rustc --print sysroot 2>/dev/null)/lib/rustlib/etc\"; exec gdb --interpreter=dap --quiet -iex 'set auto-load safe-path /' -iex \"directory $etc\"";
        let (program, args) = ws
            .transport
            .script_command(Some(&dir_remote), script, false);
        let adapter = Adapter {
            kind: AdapterKind::Gdb,
            program,
            args,
        };
        let (args, cwd, env) = match ide.active_launch(dir) {
            Some(l) => (l.args, map.remote(&l.cwd), l.env),
            None => (
                crate::designer::ide::split_args(&ide.settings.run_parameters),
                dir_remote.clone(),
                Vec::new(),
            ),
        };
        let spec = LaunchSpec {
            program: PathBuf::from(exe),
            args,
            cwd: PathBuf::from(cwd),
            env,
            stop_on_entry: false,
        };
        let arguments = support.launch_arguments(AdapterKind::Gdb, &spec);
        let mut config = self.session_config(ide, support, adapter, false, arguments, dir);
        config.path_map = Some(map);
        self.clear_console(ide, app);
        self.begin(
            ide,
            app,
            config,
            &format!("Debugging {exe} on {} with GDB", ws.label()),
        );
    }
}
