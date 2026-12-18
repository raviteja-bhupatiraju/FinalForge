//! Debugging Nim: the program built with `--debugger:native` (DWARF line
//! information that maps to the `.nim` files) and its C compiled without
//! optimization (Nim's debug options say `-g3 -Og`, which leaves locals
//! "optimized out" and breakpoints on other lines), then GDB (`gdb -i dap`) or an
//! LLDB adapter.  Its C locals are named `count_1`: inline values use the
//! Nim name.  "Break on Panic" stops in
//! `reportUnhandledError`, where an exception nobody caught ends the
//! program.

use std::path::{Path, PathBuf};

use crate::debug::AdapterKind;
use crate::designer::build::{Job, start_steps};
use crate::lang::BuildCallback;
use crate::lang::debug::DebugSupport;

pub struct NimDebug;

/// The package's `.nimble` file.
fn nimble_file(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("nimble"))
                && p.is_file()
        })
}

fn field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        k.trim().eq_ignore_ascii_case(key).then(|| {
            // A plain string's text, so that a comment after it is no part of the value.
            super::nim_build::string_value(v)
                .unwrap_or_else(|| v.trim().trim_matches('"').to_string())
        })
    })
}

/// The program `nimble build` makes: `binDir/<first bin>`.
pub fn nimble_program(dir: &Path) -> PathBuf {
    let file = nimble_file(dir);
    let text = file
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let stem = file
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| crate::designer::codegen::package_name(dir).replace('-', "_"));
    let bin = field(&text, "bin")
        .and_then(|v| v.split('"').nth(1).map(str::to_string))
        .filter(|b| !b.is_empty())
        .unwrap_or(stem);
    let bin_dir = field(&text, "binDir").unwrap_or_default();
    let base = if bin_dir.is_empty() || bin_dir == "." {
        dir.to_path_buf()
    } else {
        dir.join(bin_dir)
    };
    base.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX))
}

impl DebugSupport for NimDebug {
    fn adapters(&self) -> Vec<AdapterKind> {
        // GDB knows Nim's C names best (and nim-gdb.py); LLDB reads the
        // same DWARF.  On Windows a project with forms is compiled with
        // MSVC (`--cc:vcc`, PDB debug information), which the LLDB
        // adapters read and GDB does not: they come first there (GDB stays
        // for MinGW builds).
        if cfg!(windows) {
            vec![
                AdapterKind::CodeLldb,
                AdapterKind::LldbDap,
                AdapterKind::Gdb,
            ]
        } else {
            vec![
                AdapterKind::Gdb,
                AdapterKind::LldbDap,
                AdapterKind::CodeLldb,
            ]
        }
    }

    fn debug_build(
        &self,
        dir: &Path,
        program: &Path,
        on_event: BuildCallback,
    ) -> Result<Job, BuildCallback> {
        // nim.rs's build (a project with forms builds its CCL runtime
        // first) with DWARF line information mapping to the .nim files,
        // unoptimized (steps and frames follow the source).
        let steps = super::nim::build_steps(dir, program, &DEBUG_FLAGS);
        Ok(start_steps(
            steps,
            Some(super::nim::program_of(dir)),
            on_event,
        ))
    }

    fn panic_functions(&self) -> &'static [&'static str] {
        &["reportUnhandledError"]
    }

    fn frame_name(&self, name: &str) -> String {
        demangle(name)
    }

    fn local_name(&self, name: &str) -> String {
        local_name(name).to_string()
    }

    fn library_frame(&self, name: &str, line: usize) -> Option<&'static str> {
        crate::lang::debug::ccl_runtime_frame(name, line)
    }
}

/// The compiler flags of a debug build: DWARF for the `.nim` lines, no
/// Nim optimization, and the C compiled without optimization: Nim's
/// `gcc.options.debug` is `-g3 -Og`, made `-g3` (no `-O`: the C
/// compilers' `-O0`).  `--passC:-O0` would come before `-Og`, and a value
/// with a space (`-g3 -O0`) nimble splits into two options.
pub const DEBUG_FLAGS: [&str; 4] = [
    "--debugger:native",
    "--opt:none",
    "--gcc.options.debug:-g3",
    "--clang.options.debug:-g3",
];

/// A local's Nim name: its C name without the number Nim adds
/// (`count_1`, `total_23` are `count`, `total`); other names are kept.
pub fn local_name(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((base, n))
            if !base.is_empty()
                && !n.is_empty()
                && n.chars().all(|c| c.is_ascii_digit())
                && !base.ends_with('_') =>
        {
            base
        }
        _ => name,
    }
}

/// A Nim function's name as Nim writes it: Nim 2 gives its C functions
/// Itanium-style names (`_ZN5unit112button1ClickEN10unit1_form5Form1E...`
/// is `unit1.button1Click`; the parameters' part is left out), which the
/// adapters reading PDB (MSVC builds) show demangled
/// (`unit1::button1Click(unit1_form::Form1, ccl_classes::Button)`); an
/// anonymous proc's is `module.(anonymous)`.  Other names are kept.
pub fn demangle(name: &str) -> String {
    let Some(mut rest) = name.strip_prefix("_ZN") else {
        return demangled(name).unwrap_or_else(|| name.to_string());
    };
    let mut parts: Vec<String> = Vec::new();
    while let Some(c) = rest.chars().next() {
        if c == 'E' || !c.is_ascii_digit() {
            break;
        }
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        let Ok(len) = rest[..digits].parse::<usize>() else {
            break;
        };
        let Some(end) = digits.checked_add(len) else {
            return name.to_string();
        };
        let Some(ident) = rest.get(digits..end) else {
            return name.to_string();
        };
        parts.push(nim_part(ident));
        rest = &rest[end..];
    }
    if parts.is_empty() || !rest.starts_with('E') {
        name.to_string()
    } else {
        parts.join(".")
    }
}

fn nim_part(ident: &str) -> String {
    if ident.starts_with("colonanonymous") {
        "(anonymous)".to_string()
    } else {
        ident.to_string()
    }
}

/// `module::proc(Param, Types)` (a demangled name) as `module.proc`; a
/// name of another shape (Rust's `a::b::{closure#0}`) is `None`.
fn demangled(name: &str) -> Option<String> {
    let open = name.find('(')?;
    let path = &name[..open];
    if !name.ends_with(')') || !path.contains("::") {
        return None;
    }
    let parts: Vec<&str> = path.split("::").collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || !p.chars().all(|c| c.is_alphanumeric() || c == '_'))
    {
        return None;
    }
    Some(
        parts
            .into_iter()
            .map(nim_part)
            .collect::<Vec<_>>()
            .join("."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nim_locals_are_named_as_in_the_source() {
        crate::register();
        assert_eq!(local_name("count_1"), "count");
        assert_eq!(local_name("total_23"), "total");
        for kept in ["count", "my_var", "T5_", "colontmpD__2", "x_", "_1"] {
            assert_eq!(local_name(kept), kept);
        }
        assert_eq!(NimDebug.local_name("total_1"), "total");
        assert!(
            DEBUG_FLAGS.contains(&"--gcc.options.debug:-g3")
                && DEBUG_FLAGS.iter().all(|f| !f.contains(' ')),
            "no -Og; one word each (nimble splits at spaces)"
        );
    }

    #[test]
    fn nim_function_names_are_demangled() {
        crate::register();
        assert_eq!(
            demangle("_ZN5unit112button1ClickEN10unit1_form5Form1EN11ccl_classes6ButtonE"),
            "unit1.button1Click"
        );
        assert_eq!(
            demangle(
                "_ZN15registerMethods30colonanonymous__project1_u119_EN3ccl9ComponentEN3ccl9EventArgsE"
            ),
            "registerMethods.(anonymous)"
        );
        assert_eq!(
            demangle("_ZN3ccl10trampolineE3ptrIN3ccl9CclAppRawEE"),
            "ccl.trampoline"
        );
        for kept in [
            "main",
            "NimMainModule",
            "ccl::dyn_handler::{closure#0}",
            "_ZN99x",
            "_ZNfoo",
            "_ZN18446744073709551615xE",
        ] {
            assert_eq!(demangle(kept), kept);
        }
        assert_eq!(
            NimDebug.frame_name("_ZN6system9nimSetMemE7pointer"),
            "system.nimSetMem"
        );
        // As the adapters reading PDB show them.
        assert_eq!(
            demangle("unit1::button1Click(unit1_form::Form1, ccl_classes::Button)"),
            "unit1.button1Click"
        );
        assert_eq!(
            demangle(
                "registerMethods::colonanonymous__project1_u119_(ccl::Component, ccl::EventArgs)"
            ),
            "registerMethods.(anonymous)"
        );
        assert_eq!(
            demangle("ccl::trampoline(ptr<ccl::CclAppRaw>, uInt64, ptr<ccl::CclArgsRaw>, pointer)"),
            "ccl.trampoline"
        );
        assert_eq!(demangle("ccl::click()"), "ccl.click");
        for kept in ["main(int, char**)", "a::b<T>(x)", "a::{closure#0}(x)"] {
            assert_eq!(demangle(kept), kept);
        }
        // The runtime's frames, without symbols.
        for (runtime, line) in [
            ("ccl_terminate", 157813),
            ("ccl_click", 91),
            ("14002E44E", 3),
            ("main", 50205),
        ] {
            assert_eq!(
                NimDebug.library_frame(runtime, line),
                Some(crate::lang::debug::CCL_RUNTIME_CODE),
                "{runtime}"
            );
        }
        assert_eq!(NimDebug.library_frame("invoke_main", 206), None);
    }
}
