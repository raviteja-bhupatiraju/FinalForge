//! Tools > Options > Debugger: which adapter, where the adapters are,
//! Break on Panic, and the keyboard scheme.

use super::*;
use ccl::stdctrls::CheckBox;

const ADAPTERS: [(&str, &str); 4] = [
    ("", "Automatic (the first found)"),
    ("codelldb", "CodeLLDB"),
    ("lldb-dap", "lldb-dap (LLVM)"),
    ("gdb", "GDB (14 or later)"),
];
const SCHEMES: [(&str, &str); 3] = [
    ("", "Final Forge: Delphi keys, Shift+F9 debugs"),
    ("delphi", "Delphi / Lazarus: F9 debugs, Shift+Ctrl+F9 runs"),
    ("vs", "Visual Studio: F5 debugs, Ctrl+F5 runs, F10/F11 step"),
];

#[derive(Default)]
pub struct DebuggerOptions {
    adapter: Option<Handle<ComboBox>>,
    paths: Vec<(AdapterKind, Handle<Edit>)>,
    panic: Option<Handle<CheckBox>>,
    scheme: Option<Handle<ComboBox>>,
    smart_f9: Option<Handle<CheckBox>>,
    inline: Option<Handle<CheckBox>>,
    skip_libs: Option<Handle<CheckBox>>,
}

impl OptionsPage for DebuggerOptions {
    fn caption(&self) -> &str {
        "Debugger"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Debug adapter");
        let current = values.get(SET_ADAPTER).unwrap_or_default();
        let at = ADAPTERS
            .iter()
            .position(|(id, _)| *id == current)
            .unwrap_or(0) as i32;
        self.adapter = Some(page.combo(
            app,
            "&Debug adapter:",
            ADAPTERS.iter().map(|(_, l)| l.to_string()).collect(),
            at,
            Width::Fixed(300),
        ));
        for k in AdapterKind::configurable() {
            let e = page.path(
                app,
                &format!("{}:", k.name()),
                values.get(&path_setting(k)).unwrap_or_default(),
                "Automatic (PATH and the usual folders)",
                move |text| {
                    Status::of(
                        adapters::find(k, text).map(|a| a.program).as_deref(),
                        k.install_hint(),
                    )
                },
            );
            self.paths.push((k, e));
        }
        page.gap(4);
        page.note(app, "Debug > Debugger Setup lists the adapters found; Debug > Download Debug Adapter fetches CodeLLDB.");
        page.group(app, "While debugging");
        self.panic = Some(page.check(app, "Break on &panic", values.get_bool(SET_PANIC, true)));
        page.note(
            app,
            "Rust: rust_begin_unwind; Nim: an unhandled exception; Zig: the panic handler.",
        );
        self.inline = Some(page.check(
            app,
            "Show &inline values",
            values.get_bool(SET_INLINE, true),
        ));
        page.note(
            app,
            "While paused, variables' values at the end of the lines that use them.",
        );
        self.skip_libs = Some(page.check(
            app,
            "Skip &library and std frames when stepping into",
            values.get_bool(stepfilter::SET_SKIP_LIBS, true),
        ));
        page.note(
            app,
            "Step Into steps out of code outside the project (std, crates of the registry). Skipped frames show dimmed in the Call Stack. A project adds patterns in .forge/debug.json (skipFiles).",
        );
        page.group(app, "Keys");
        let cur = values.get(SET_KEYS).unwrap_or_default();
        let at = SCHEMES.iter().position(|(id, _)| *id == cur).unwrap_or(0) as i32;
        let scheme = page.combo(
            app,
            "&Keyboard scheme:",
            SCHEMES.iter().map(|(_, l)| l.to_string()).collect(),
            at,
            Width::Fill,
        );
        page.note(
            app,
            "Changes the run and debug keys in Key Mappings (other keys stay as they are).",
        );
        self.scheme = Some(scheme);
        self.smart_f9 = Some(page.check(
            app,
            "F&9 debugs when breakpoints are set, and continues a paused program",
            values.get_bool(SET_SMART_F9, true),
        ));
        page.note(app, "With the Final Forge scheme.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.adapter {
            let i = app[c].item_index().max(0) as usize;
            values.set(SET_ADAPTER, ADAPTERS.get(i).map_or("", |(id, _)| *id));
        }
        for (k, e) in &self.paths {
            values.set(&path_setting(*k), app[*e].text().trim());
        }
        if let Some(p) = self.panic {
            values.set(SET_PANIC, if app[p].checked() { "true" } else { "false" });
        }
        if let Some(s) = self.scheme {
            let i = app[s].item_index().max(0) as usize;
            values.set(SET_KEYS, SCHEMES.get(i).map_or("", |(id, _)| *id));
        }
        if let Some(s) = self.smart_f9 {
            values.set(
                SET_SMART_F9,
                if app[s].checked() { "true" } else { "false" },
            );
        }
        if let Some(s) = self.skip_libs {
            values.set(
                stepfilter::SET_SKIP_LIBS,
                if app[s].checked() { "true" } else { "false" },
            );
        }
        if let Some(s) = self.inline {
            values.set(SET_INLINE, if app[s].checked() { "true" } else { "false" });
        }
    }
}
