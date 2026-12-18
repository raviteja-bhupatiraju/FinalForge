//! Tells the library where the repository is: `ccl::SOURCE_DIR` (the folder that holds `crates/`,
//! `samples/` and `packages/`), without a `..` in it, so that paths built from it compare as text.

/// The C++ runtime helpers CCL supplies for older MSVC toolsets (see `widgetsets::skia::msvc_shims`); a toolset whose
/// `msvcprt.lib` has one already must not get CCL's copy too (LNK1169, "one or more multiply defined symbols").
const SHIMMED: [&str; 2] = ["__std_find_first_of_trivial_pos_1", "__std_search_1"];

/// The folders the MSVC linker searches: `LIB`, the `-L` flags (cargo-xwin) and the installed toolset's own.
fn msvc_lib_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    let split = |v: std::ffi::OsString| std::env::split_paths(&v).collect::<Vec<_>>();
    dirs.extend(std::env::var_os("LIB").map(split).unwrap_or_default());
    let flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    for arg in flags.split('\x1f') {
        if let Some(dir) = arg.strip_prefix("-L") {
            dirs.push(dir.trim_start_matches("native=").into());
        }
    }
    let target = std::env::var("TARGET").unwrap_or_default();
    if let Some(tool) = cc::windows_registry::find_tool(&target, "link.exe") {
        #[allow(deprecated)] // `get_envs` is newer than some lock files' cc
        for (k, v) in tool.env() {
            if k.to_str() == Some("LIB") {
                dirs.extend(split(v.clone()));
            }
        }
    }
    dirs
}

/// Which of [`SHIMMED`] the installed C++ runtime lacks; all of them when `msvcprt.lib` cannot be found.
fn missing_helpers() -> Vec<&'static str> {
    let lib = msvc_lib_dirs()
        .into_iter()
        .find_map(|d| std::fs::read(d.join("msvcprt.lib")).ok());
    let has = |name: &str| {
        lib.as_ref()
            .is_some_and(|b| b.windows(name.len()).any(|w| w == name.as_bytes()))
    };
    SHIMMED.into_iter().filter(|n| !has(n)).collect()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for name in SHIMMED {
        println!("cargo:rustc-check-cfg=cfg(ccl_shim_{name})");
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        println!("cargo:rerun-if-env-changed=LIB");
        for name in missing_helpers() {
            println!("cargo:rustc-cfg=ccl_shim_{name}");
        }
    }
    let manifest = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    );
    let root = manifest
        .parent()
        .and_then(std::path::Path::parent)
        .unwrap_or(&manifest);
    // REL-13: the release drivers set CCL_SOURCE_DIR_OVERRIDE (to a marker that is not a folder) so a shipped binary
    // carries neither the builder's paths nor a source folder it could fall back to at run time.
    println!("cargo:rerun-if-env-changed=CCL_SOURCE_DIR_OVERRIDE");
    match std::env::var("CCL_SOURCE_DIR_OVERRIDE") {
        Ok(v) if !v.is_empty() => println!("cargo:rustc-env=CCL_SOURCE_DIR={v}"),
        _ => println!("cargo:rustc-env=CCL_SOURCE_DIR={}", root.display()),
    }
}
