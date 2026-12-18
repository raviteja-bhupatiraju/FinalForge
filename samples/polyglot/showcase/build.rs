//! Builds the program's Zig and Nim parts as static libraries in OUT_DIR
//! and links them in, when their compilers are on this machine:
//!
//! * `zig build-lib -static zig/filters.zig`  -> libfilters.a (filters.lib)
//! * `nim c --app:staticlib nim/textstats.nim` -> libtextstats.a (textstats.lib)
//!
//! Each is behind a Cargo feature (`zig`, `nim`, both on by default).  When
//! a feature is on but its compiler is missing, the build goes on with a
//! warning and the program uses its Rust fallback for that part (the
//! `has_zig` / `has_nim` cfgs say which were linked), so `cargo build`
//! works with Rust alone.  `ZIG` and `NIM` name the compilers when they
//! are not on PATH.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_zig)");
    println!("cargo::rustc-check-cfg=cfg(has_nim)");
    println!("cargo::rerun-if-env-changed=ZIG");
    println!("cargo::rerun-if-env-changed=NIM");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if env::var_os("CARGO_FEATURE_ZIG").is_some() {
        build_zig(&out, msvc);
    }
    if env::var_os("CARGO_FEATURE_NIM").is_some() {
        build_nim(&out, msvc);
    }
}

/// The compiler `var` names (or `default`), if it runs.
fn tool(var: &str, default: &str, version_arg: &str) -> Option<(PathBuf, String)> {
    let exe = env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| default.into());
    let out = Command::new(&exe)
        .arg(version_arg)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let version = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    Some((exe, version))
}

/// Runs a compiler; a failure stops the build with what it said.
fn run(cmd: &mut Command, what: &str) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    if !out.status.success() {
        panic!(
            "{what} failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The library's file name for the target (`libx.a` or `x.lib`).
fn lib_file(out: &Path, name: &str, msvc: bool) -> PathBuf {
    out.join(if msvc {
        format!("{name}.lib")
    } else {
        format!("lib{name}.a")
    })
}

fn build_zig(out: &Path, msvc: bool) {
    println!("cargo::rerun-if-changed=zig/filters.zig");
    let Some((zig, version)) = tool("ZIG", "zig", "version") else {
        println!(
            "cargo::warning=Zig was not found (install it from https://ziglang.org, or set ZIG): the pixel filters use their Rust fallback."
        );
        return;
    };
    // Zig names targets like Rust does, in its own words: x86_64-linux-gnu,
    // x86_64-windows-msvc, aarch64-macos.  `baseline` CPU: the program runs
    // on any machine of the architecture, as Rust's own code does.
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let os = match env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "macos" => "macos".to_string(),
        os => format!("{os}-{}", env::var("CARGO_CFG_TARGET_ENV").unwrap()),
    };
    let lib = lib_file(out, "filters", msvc);
    run(
        Command::new(&zig)
            .args([
                "build-lib",
                "-static",
                "-O",
                "ReleaseFast",
                "-fPIC",
                "-mcpu=baseline",
                "-target",
            ])
            .arg(format!("{arch}-{os}"))
            .arg(format!("-femit-bin={}", lib.display()))
            .arg("--cache-dir")
            .arg(out.join("zig-cache"))
            .arg("zig/filters.zig"),
        "zig build-lib",
    );
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=filters");
    println!("cargo::rustc-cfg=has_zig");
    println!("cargo::rustc-env=POLYGLOT_ZIG=Zig {version}");
}

fn build_nim(out: &Path, msvc: bool) {
    println!("cargo::rerun-if-changed=nim/textstats.nim");
    let Some((nim, version)) = tool("NIM", "nim", "--version") else {
        println!(
            "cargo::warning=Nim was not found (install it from https://nim-lang.org, or set NIM): the text statistics use their Rust fallback."
        );
        return;
    };
    let lib = lib_file(out, "textstats", msvc);
    let mut cmd = Command::new(&nim);
    // --noMain: Rust has the main; --nimMainPrefix: the runtime's start is
    // textstatsNimMain (two Nim libraries would not clash); useMalloc: Nim
    // allocates with the C library's malloc, like Rust does.
    cmd.args([
        "c",
        "--app:staticlib",
        "--noMain",
        "--nimMainPrefix:textstats",
        "-d:release",
        "-d:useMalloc",
        "--hints:off",
    ]);
    if msvc {
        // The MSVC ABI, which Rust's msvc targets link.
        cmd.arg("--cc:vcc");
    } else {
        // Rust links position-independent executables.
        cmd.arg("--passC:-fPIC");
    }
    cmd.arg(format!("--nimcache:{}", out.join("nimcache").display()))
        .arg(format!("-o:{}", lib.display()))
        .arg("nim/textstats.nim");
    run(&mut cmd, "nim c --app:staticlib");
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=textstats");
    println!("cargo::rustc-cfg=has_nim");
    let version = version
        .split(" [")
        .next()
        .unwrap_or(&version)
        .replace("Nim Compiler Version", "Nim");
    println!("cargo::rustc-env=POLYGLOT_NIM={}", version.trim());
}
