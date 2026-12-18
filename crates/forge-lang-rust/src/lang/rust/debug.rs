//! Debugging Rust: a `dev` build, CodeLLDB (its Rust formatters on with
//! `sourceLanguages`), lldb-dap with rustc's own LLDB formatters
//! (`lib/rustlib/etc/lldb_lookup.py`), or GDB (rustc's pretty printers
//! load from the program, their folder made safe).  "Break on Panic" is a
//! function breakpoint on `rust_begin_unwind`, where every panic starts
//! (`rust_panic`, after the message, does not stop under LLDB on Windows).
//!
//! CodeLLDB loads rustc's formatters itself when it finds both
//! `lldb_lookup.py` and `lldb_commands` in the toolchain; MSVC toolchains
//! ship no `lldb_commands` (their `lldb_lookup.py` registers everything
//! when imported), so CodeLLDB said "Could not find LLDB data formatters"
//! and showed raw values.  Final Forge copies the toolchain's scripts into
//! a folder of its own with an empty `lldb_commands` and points CodeLLDB
//! there (`_adapterSettings.scriptConfig.lang.rust.formatters`): `Vec`,
//! `String`, `Option`, `HashMap`, `Rc` and enums show as Rust writes them.
//!
//! "variable not available" for a local under MSVC (PDB) is not missing
//! debug information (the `dev` profile has it all): the variable's live
//! range has not started yet at the paused line (its `let` is below), or
//! it is a temporary of a macro.  The Locals pane says so.

use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::debug::AdapterKind;
use crate::lang::debug::{DebugSupport, LaunchSpec, generic_launch};

pub struct RustDebug;

/// `rustc --print sysroot` (once).
fn sysroot() -> Option<&'static PathBuf> {
    static SYSROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    SYSROOT
        .get_or_init(|| {
            let rustc = crate::lang::find_on_path("rustc").or_else(|| {
                crate::lang::home_dir()
                    .map(|h| {
                        h.join(".cargo")
                            .join("bin")
                            .join(format!("rustc{}", std::env::consts::EXE_SUFFIX))
                    })
                    .filter(|p| p.is_file())
            })?;
            let line = crate::lang::program_version(&rustc, &["--print", "sysroot"])?;
            let p = PathBuf::from(line.trim());
            p.is_dir().then_some(p)
        })
        .as_ref()
}

/// rustc's debugger scripts folder.
fn etc() -> Option<PathBuf> {
    sysroot()
        .map(|s| s.join("lib").join("rustlib").join("etc"))
        .filter(|p| p.is_dir())
}

/// A folder with rustc's LLDB scripts and an empty `lldb_commands`, the
/// way CodeLLDB wants them (made once per toolchain, kept up to date).
pub fn codelldb_formatters() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let etc = etc()?;
        if etc.join("lldb_commands").is_file() {
            return Some(etc);
        }
        let base = crate::debug::install::adapters_dir()?;
        make_formatters(&etc, &base.join("rust-formatters")).ok()
    })
    .clone()
}

/// Copies `etc`'s Python scripts into a folder under `base` named after
/// `etc` (one per toolchain), with an empty `lldb_commands`.
pub fn make_formatters(etc: &std::path::Path, base: &std::path::Path) -> std::io::Result<PathBuf> {
    let key = etc
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        });
    let dir = base.join(format!("{key:016x}"));
    std::fs::create_dir_all(&dir)?;
    for e in std::fs::read_dir(etc)?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "py") {
            let to = dir.join(e.file_name());
            let fresh = std::fs::metadata(&to).and_then(|m| m.modified()).ok()
                >= std::fs::metadata(&p).and_then(|m| m.modified()).ok()
                && to.is_file();
            if !fresh {
                std::fs::copy(&p, &to)?;
            }
        }
    }
    let cmds = dir.join("lldb_commands");
    if !cmds.is_file() {
        std::fs::write(
            &cmds,
            "# rustc's lldb_lookup.py registers its formatters when imported.
",
        )?;
    }
    Ok(dir)
}

impl DebugSupport for RustDebug {
    fn panic_symbols(&self, exe: &std::path::Path) -> Vec<String> {
        mangled_panic_symbols(exe)
    }
    fn panic_functions(&self) -> &'static [&'static str] {
        // LLDB matches the base name; GDB wants std's own path (Rust 1.9x
        // names it `__rustc::rust_begin_unwind`).
        &["rust_begin_unwind", "__rustc::rust_begin_unwind"]
    }

    fn adapter_args(&self, adapter: AdapterKind) -> Vec<String> {
        if adapter == AdapterKind::Gdb {
            gdb_args()
        } else {
            Vec::new()
        }
    }

    fn launch_arguments(&self, adapter: AdapterKind, spec: &LaunchSpec) -> Value {
        let mut v = generic_launch(adapter, spec);
        let mut env = spec.env.clone();
        if !env.iter().any(|(k, _)| k == "RUST_BACKTRACE") {
            env.push(("RUST_BACKTRACE".into(), "1".into()));
        }
        match adapter {
            AdapterKind::CodeLldb => {
                v["sourceLanguages"] = json!(["rust"]);
                v["env"] = json!(
                    env.iter()
                        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                        .collect::<serde_json::Map<String, Value>>()
                );
                // CodeLLDB loads rustc's formatters from a folder with both
                // scripts (MSVC toolchains have no lldb_commands: see the
                // module docs); else they are imported directly.
                if let Some(dir) = codelldb_formatters() {
                    v["_adapterSettings"] = json!({ "scriptConfig": { "lang": { "rust": { "formatters": dir.to_string_lossy().replace('\\', "/") } } } });
                } else if let Some(script) = etc()
                    .map(|e| e.join("lldb_lookup.py"))
                    .filter(|p| p.is_file())
                {
                    v["initCommands"] = json!([format!(
                        "command script import \"{}\"",
                        script.to_string_lossy().replace('\\', "/")
                    )]);
                }
            }
            AdapterKind::LldbDap => {
                v["env"] = json!(
                    env.iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                );
                if let Some(script) = etc()
                    .map(|e| e.join("lldb_lookup.py"))
                    .filter(|p| p.is_file())
                {
                    v["initCommands"] = json!([format!(
                        "command script import \"{}\"",
                        script.to_string_lossy().replace('\\', "/")
                    )]);
                }
            }
            AdapterKind::Gdb => {
                // GDB's `env` replaces the whole environment: the IDE's with these on top.
                v = generic_launch(
                    adapter,
                    &LaunchSpec {
                        env,
                        ..spec.clone()
                    },
                );
            }
            AdapterKind::CrawDap | AdapterKind::DelveDap | AdapterKind::Debugpy => {}
        }
        v
    }
}

/// The program's own (v0-mangled) names of `rust_begin_unwind`
/// (`_RNvCs..._7___rustc17rust_begin_unwind`): LLDB before 22 finds the
/// panic function by that name only, not by `__rustc::rust_begin_unwind`
/// or its base name.  Read from the executable's symbol names.
pub fn mangled_panic_symbols(exe: &std::path::Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(exe) else {
        return Vec::new();
    };
    let tail = b"17rust_begin_unwind";
    let mangled = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(i) = bytes[from..]
        .windows(tail.len())
        .position(|w| w == tail)
        .map(|i| i + from)
    {
        from = i + tail.len();
        // The whole name ends there (a NUL in the string table).
        if bytes.get(from).is_some_and(|c| mangled(*c)) {
            continue;
        }
        let mut start = i;
        while start > 0 && mangled(bytes[start - 1]) {
            start -= 1;
        }
        let name = String::from_utf8_lossy(&bytes[start..from]).to_string();
        if name.starts_with("_R") && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// GDB's arguments that let rustc's pretty printers load, as `rust-gdb`
/// does: the program names `gdb_load_rust_pretty_printers.py` in
/// `.debug_gdb_scripts`, GDB finds it on its source path (else "Missing
/// auto-load script" and raw structs) and runs it once the folder is safe.
pub fn gdb_args() -> Vec<String> {
    match etc() {
        // Quoted: `directory` splits its argument at spaces.
        Some(e) => vec![
            "-iex".into(),
            format!("add-auto-load-safe-path {}", e.to_string_lossy()),
            "-iex".into(),
            format!("directory \"{}\"", e.to_string_lossy()),
        ],
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mangled_panic_function_is_found_in_the_program() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-mangled-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("prog");
        std::fs::write(&exe, b"\x7fELF..\0_RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind\0other\0_RNvCsX_7___rustc17rust_begin_unwindx\0__rustc::rust_begin_unwind\0").unwrap();
        assert_eq!(
            mangled_panic_symbols(&exe),
            ["_RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind"]
        );
        assert!(mangled_panic_symbols(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formatters_folder_has_the_scripts_and_lldb_commands() {
        crate::register();
        let root = std::env::temp_dir().join(format!("rs-fmt-{}", std::process::id()));
        let etc = root.join("etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("lldb_lookup.py"), "x").unwrap();
        std::fs::write(etc.join("lldb_providers.py"), "y").unwrap();
        std::fs::write(etc.join("libstd.natvis"), "z").unwrap();
        let dir = make_formatters(&etc, &root.join("out")).unwrap();
        assert!(
            dir.join("lldb_lookup.py").is_file()
                && dir.join("lldb_providers.py").is_file()
                && dir.join("lldb_commands").is_file()
        );
        assert!(!dir.join("libstd.natvis").exists());
        assert_eq!(
            make_formatters(&etc, &root.join("out")).unwrap(),
            dir,
            "one folder per toolchain"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rust_frames_are_external_code() {
        use crate::lang::debug::DebugSupport;
        crate::register();
        assert_eq!(
            crate::lang::rust::debug::RustDebug.library_frame("7FF62811E44E", 3),
            Some(crate::lang::debug::EXTERNAL_CODE)
        );
    }

    #[test]
    fn rust_launches_under_each_adapter_with_its_environment() {
        use crate::debug::AdapterKind;
        use crate::lang::debug::{DebugSupport, LaunchSpec, generic_launch};
        use serde_json::json;
        use std::path::PathBuf;
        crate::register();
        let spec = LaunchSpec {
            program: PathBuf::from("/p/target/debug/p"),
            args: vec!["a b".into()],
            cwd: PathBuf::from("/p"),
            env: vec![("K".into(), "V".into())],
            stop_on_entry: false,
        };
        let rust: &dyn DebugSupport = &crate::lang::rust::debug::RustDebug;
        let c = rust.launch_arguments(AdapterKind::CodeLldb, &spec);
        assert_eq!(c["sourceLanguages"], json!(["rust"]));
        assert_eq!(c["env"]["K"], json!("V"));
        let l = rust.launch_arguments(AdapterKind::LldbDap, &spec);
        assert_eq!(l["env"], json!(["K=V", "RUST_BACKTRACE=1"]));
        assert_eq!(l["args"], json!(["a b"]));
        let g = rust.launch_arguments(AdapterKind::Gdb, &spec);
        assert_eq!(g["program"], json!("/p/target/debug/p"));
        // GDB's `env` is the whole environment: the IDE's, with the spec's on top.
        assert_eq!(
            (g["env"]["K"].clone(), g["env"]["RUST_BACKTRACE"].clone()),
            (json!("V"), json!("1"))
        );
        // Windows keeps the variable as `Path` (names are case-insensitive there): find it by name, ignoring case.
        let path = std::env::var("PATH").unwrap_or_default();
        let kept = g["env"].as_object().and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
                .map(|(_, v)| v.clone())
        });
        assert_eq!(kept, Some(json!(path)), "the IDE's environment is kept");
        let plain = generic_launch(
            AdapterKind::Gdb,
            &LaunchSpec {
                env: Vec::new(),
                ..spec.clone()
            },
        );
        assert!(
            plain.get("env").is_none(),
            "no env: the program inherits GDB's"
        );
        assert_eq!(
            rust.panic_functions(),
            ["rust_begin_unwind", "__rustc::rust_begin_unwind"]
        );
    }
}
