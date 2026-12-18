//! Debugging Zig: `zig build` in Debug mode (DWARF on Linux, PDB on
//! Windows), then lldb-dap, GDB or CodeLLDB.  "Break on Panic" stops in
//! the standard library's panic handler.
//!
//! On x86-64 Linux a Debug build is made by Zig's own backend (Zig 0.15
//! and later), not LLVM, and neither debugger reads all of its debug
//! information: LLDB places breakpoints in every file but shows no
//! variables (Locals empty), GDB shows the variables but files other than
//! the root's have no code for it ("No compiled code for line", a form's
//! unit).  LLDB comes first: breakpoints matter more.  A build made by
//! LLVM (`-fllvm`, `.use_llvm = true` in `build.zig`) works fully under
//! both, so the `build.zig` Final Forge generates asks for LLVM in Debug
//! (`.use_llvm = if (std.ascii.eqlIgnoreCase(@tagName(optimize), "debug")) true else null`,
//! which reads the mode's name the same in every Zig version); a project made
//! before that has to add the line to its `addExecutable` options.

use crate::debug::AdapterKind;
use crate::lang::debug::DebugSupport;

pub struct ZigDebug;

impl DebugSupport for ZigDebug {
    fn adapters(&self) -> Vec<AdapterKind> {
        if cfg!(windows) {
            vec![AdapterKind::LldbDap, AdapterKind::CodeLldb]
        } else {
            vec![
                AdapterKind::LldbDap,
                AdapterKind::Gdb,
                AdapterKind::CodeLldb,
            ]
        }
    }

    fn panic_functions(&self) -> &'static [&'static str] {
        // `std.debug.defaultPanic` (Zig 0.14 and later), `builtin.default_panic`
        // before; a name the program lacks is reported and skipped.
        &["debug.defaultPanic"]
    }

    fn frame_name(&self, name: &str) -> String {
        frame_name(name)
    }

    fn library_frame(&self, name: &str, line: usize) -> Option<&'static str> {
        crate::lang::debug::ccl_runtime_frame(name, line)
    }
}

/// A Zig function's name without the suffix Zig gives an instance of a
/// generic function (`gen__func_693`, `format__anon_1234` are `gen`,
/// `format`).  The rest is as the debug information has it: qualified
/// in DWARF (`unit1.Handlers.button1Click`), the bare name in PDB.
pub fn frame_name(name: &str) -> String {
    let mut out = name.to_string();
    for marker in ["__func_", "__anon_", "__struct_", "__enum_", "__union_"] {
        if let Some(i) = out.rfind(marker)
            && i > 0
            && !out[i + marker.len()..].is_empty()
            && out[i + marker.len()..].chars().all(|c| c.is_ascii_digit())
        {
            out.truncate(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zig_frames_are_named_as_zig_names_them() {
        crate::register();
        assert_eq!(frame_name("gen__func_693"), "gen");
        assert_eq!(frame_name("fmt.format__anon_1234"), "fmt.format");
        for kept in [
            "button1Click",
            "unit1.Handlers.button1Click",
            "main",
            "__func_1",
            "a__anon_x",
        ] {
            assert_eq!(frame_name(kept), kept);
        }
        assert_eq!(
            ZigDebug.frame_name("ccl.trampoline__anon_77"),
            "ccl.trampoline"
        );
        assert_eq!(
            ZigDebug.library_frame("main", 50205),
            Some(crate::lang::debug::CCL_RUNTIME_CODE)
        );
        assert_eq!(ZigDebug.library_frame("callMain", 788), None);
        // LLDB places breakpoints in every file of a self-hosted build.
        assert_eq!(ZigDebug.adapters()[0], AdapterKind::LldbDap);
    }
}
