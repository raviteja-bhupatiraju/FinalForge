//! A `cargo.exe` for Wine, where there is no Windows toolchain.  `cargo test` (and everything but a build) runs the
//! host's real cargo; `cargo build`, `rustc` and `run` do not compile anything: they make an empty
//! target\debug\<name>.exe and answer as cargo does, so the IDE goes on to debug it under the scripted debug adapter
//! (FINAL_FORGE_FAKE_DEBUGGER), which does not run the program.
#[path = "../unix.rs"]
mod unix;

use std::time::Duration;

fn package_name(manifest: &str) -> String {
    let mut in_package = false;
    for line in manifest.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_package = l == "[package]";
        } else if in_package && let Some(rest) = l.strip_prefix("name") && let Some((_, v)) = rest.split_once('=') {
            return v.trim().trim_matches('"').to_string();
        }
    }
    "program".into()
}

fn json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sub = args.iter().find(|a| !a.starts_with('+') && !a.starts_with('-')).cloned().unwrap_or_default();
    if !matches!(sub.as_str(), "build" | "rustc" | "run") {
        let host: Vec<String> = args.iter().map(|a| unix::unix_arg(a)).collect();
        std::process::exit(unix::run("cargo", &host, None, Duration::from_secs(1500), true, false));
    }
    let cwd = std::env::current_dir().unwrap();
    let manifest = std::fs::read_to_string(cwd.join("Cargo.toml")).unwrap_or_default();
    let name = package_name(&manifest);
    let exe = cwd.join("target").join("debug").join(format!("{name}.exe"));
    let _ = std::fs::create_dir_all(exe.parent().unwrap());
    let _ = std::fs::write(&exe, b"MZ");
    eprintln!("   Compiling {name} v0.1.0 ({})", cwd.display());
    eprintln!("    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.42s");
    if args.iter().any(|a| a.starts_with("--message-format")) {
        let (m, e, s) = (json(&cwd.join("Cargo.toml").to_string_lossy()), json(&exe.to_string_lossy()), json(&cwd.join("src").join("main.rs").to_string_lossy()));
        println!(
            "{{\"reason\":\"compiler-artifact\",\"package_id\":\"{name} 0.1.0 (path+file:///{p})\",\"manifest_path\":\"{m}\",\"target\":{{\"kind\":[\"bin\"],\"crate_types\":[\"bin\"],\"name\":\"{name}\",\"src_path\":\"{s}\",\"edition\":\"2024\",\"doc\":true,\"doctest\":false,\"test\":true}},\"profile\":{{\"opt_level\":\"0\",\"debuginfo\":2,\"debug_assertions\":true,\"overflow_checks\":true,\"test\":false}},\"features\":[],\"filenames\":[\"{e}\"],\"executable\":\"{e}\",\"fresh\":false}}",
            p = json(&cwd.to_string_lossy())
        );
        println!("{{\"reason\":\"build-finished\",\"success\":true}}");
    }
}
