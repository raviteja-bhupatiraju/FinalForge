//! The compiler's parallel frontend for the programs the IDE builds.
//!
//! rustc spends most of a cold build of a large crate in its frontend (parsing, type checking), which is one thread
//! unless asked: `-Zthreads=N` runs it on N.  Measured on a 56-core machine for a 260k-line crate: 164 s with one
//! thread, 93 s with 8, 84 s with 16, 95 s with 32 (a fresh build; edits of a built crate gain little).  So the IDE asks
//! for as many threads as the machine has up to [`MAX_THREADS`], and not at all below [`MIN_CORES`] cores.
//!
//! `-Z` flags exist on the nightly compiler only.  The IDE adds the flag when the project's toolchain is nightly; a
//! stable toolchain gets it only when Tools > Options > Rust says so (it then sets `RUSTC_BOOTSTRAP=1`, which the Rust
//! project does not support).  The flag goes in `RUSTFLAGS`, which replaces the flags of a cargo config file, so
//! nothing is added when the environment or a config file already sets `rustflags` (the IDE never overrides them).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};

/// Fewer cores than this: the parallel frontend does not pay.
pub const MIN_CORES: usize = 4;
/// More threads than this made builds slower in the measurements above.
pub const MAX_THREADS: usize = 16;

/// When the IDE asks for the parallel frontend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Never.
    Off,
    /// When the project's toolchain is nightly (the default).
    Nightly,
    /// Also on a stable toolchain, with `RUSTC_BOOTSTRAP=1`.
    Stable,
}

static MODE: AtomicU8 = AtomicU8::new(1);

/// Sets the mode (Tools > Options > Rust); builds started afterwards use it.
pub fn set_mode(m: Mode) {
    MODE.store(m as u8, Ordering::Relaxed);
}

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        0 => Mode::Off,
        2 => Mode::Stable,
        _ => Mode::Nightly,
    }
}

/// The frontend threads for a machine with `cores` cores (`None`: leave it alone).
pub fn threads_for(cores: usize) -> Option<usize> {
    (cores >= MIN_CORES).then(|| cores.min(MAX_THREADS))
}

/// Whether the `rustc -vV` output `vv` is of a nightly (or a dev build) compiler.
pub fn is_nightly(vv: &str) -> bool {
    vv.lines()
        .find_map(|l| l.strip_prefix("release:"))
        .is_some_and(|r| r.contains("-nightly") || r.contains("-dev"))
}

/// What to add to a cargo process.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// The whole value of `RUSTFLAGS`.
    pub rustflags: String,
    /// Also set `RUSTC_BOOTSTRAP=1` (a stable toolchain).
    pub bootstrap: bool,
}

/// The decision, without touching the machine: `rustflags` is the current `RUSTFLAGS`, `encoded` whether
/// `CARGO_ENCODED_RUSTFLAGS` is set, `config` whether a cargo config (or `CARGO_BUILD_RUSTFLAGS`) sets flags.
pub fn plan_for(
    mode: Mode,
    nightly: bool,
    cores: usize,
    rustflags: Option<&str>,
    encoded: bool,
    config: bool,
) -> Option<Plan> {
    if mode == Mode::Off || (!nightly && mode != Mode::Stable) || encoded {
        return None;
    }
    let threads = threads_for(cores)?;
    let existing = rustflags.map(str::trim).filter(|s| !s.is_empty());
    if existing.is_some_and(|f| f.contains("threads=")) || (existing.is_none() && config) {
        return None;
    }
    let flag = format!("-Zthreads={threads}");
    Some(Plan {
        rustflags: existing.map_or(flag.clone(), |f| format!("{f} {flag}")),
        bootstrap: !nightly,
    })
}

/// Whether a cargo config file that applies to a build in `dir` mentions `rustflags` (`dir` and its parents, then
/// `$CARGO_HOME`), or `CARGO_BUILD_RUSTFLAGS` is set.
pub fn config_sets_rustflags(dir: &Path) -> bool {
    if std::env::var_os("CARGO_BUILD_RUSTFLAGS").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    let mut folders: Vec<PathBuf> = dir.ancestors().map(|d| d.join(".cargo")).collect();
    if let Some(bin) = super::toolchain::cargo_bin_dir() {
        folders.extend(bin.parent().map(Path::to_path_buf));
    }
    folders
        .iter()
        .flat_map(|f| ["config.toml", "config"].map(|n| f.join(n)))
        .any(|p| std::fs::read_to_string(p).is_ok_and(|t| text_sets_rustflags(&t)))
}

/// Whether the cargo config `text` sets `rustflags` (a mention in a comment does not).
fn text_sets_rustflags(text: &str) -> bool {
    text.lines()
        .any(|l| !l.trim_start().starts_with('#') && l.contains("rustflags"))
}

/// Whether the `rustc` that a build in `dir` runs is a nightly one (rustup picks the toolchain by the folder).
fn rustc_is_nightly(dir: &Path) -> bool {
    let rustc = super::toolchain::cargo_bin_dir()
        .map(|b| b.join(format!("rustc{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("rustc"));
    let mut cmd = Command::new(rustc);
    cmd.arg("-vV")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    // Run at the start of every build: no console window may flash up (Windows).
    crate::workflow::hide_console(&mut cmd);
    if let Some(path) = super::toolchain::path_with_cargo_bin() {
        cmd.env("PATH", path);
    }
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| is_nightly(&String::from_utf8_lossy(&o.stdout)))
}

/// Adds the parallel frontend to the cargo process `cmd` (a build in `dir`), when the mode, the toolchain, the machine
/// and the project's own flags allow it.
pub fn apply(cmd: &mut Command, dir: &Path) {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if threads_for(cores).is_none() {
        return;
    }
    let rustflags = std::env::var("RUSTFLAGS").ok();
    let encoded = std::env::var_os("CARGO_ENCODED_RUSTFLAGS").is_some();
    let nightly = rustc_is_nightly(dir);
    if let Some(p) = plan_for(
        mode,
        nightly,
        cores,
        rustflags.as_deref(),
        encoded,
        config_sets_rustflags(dir),
    ) {
        cmd.env("RUSTFLAGS", p.rustflags);
        if p.bootstrap {
            cmd.env("RUSTC_BOOTSTRAP", "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NIGHTLY: &str = "rustc 1.101.0-nightly (76456a688 2026-10-25)\nbinary: rustc\nrelease: 1.101.0-nightly\nLLVM version: 21.1.0\n";
    const STABLE: &str = "rustc 1.99.1 (58cf8f9c3 2026-10-13)\nbinary: rustc\nrelease: 1.99.1\n";

    #[test]
    fn threads_follow_the_cores_within_limits() {
        assert_eq!(threads_for(1), None);
        assert_eq!(threads_for(3), None);
        assert_eq!(threads_for(4), Some(4));
        assert_eq!(threads_for(12), Some(12));
        assert_eq!(threads_for(56), Some(MAX_THREADS));
    }

    #[test]
    fn nightly_and_dev_compilers_are_told_from_stable_and_beta() {
        assert!(is_nightly(NIGHTLY));
        assert!(is_nightly("release: 1.102.0-dev\n"));
        assert!(!is_nightly(STABLE));
        assert!(!is_nightly("release: 1.100.0-beta.2\n"));
        assert!(!is_nightly(""));
    }

    #[test]
    fn the_plan_follows_mode_toolchain_and_the_projects_own_flags() {
        let p = |mode, nightly, cores, flags: Option<&str>, encoded, config| {
            plan_for(mode, nightly, cores, flags, encoded, config)
        };
        // Nightly: the flag, with the threads of the machine.
        assert_eq!(
            p(Mode::Nightly, true, 8, None, false, false),
            Some(Plan {
                rustflags: "-Zthreads=8".into(),
                bootstrap: false
            })
        );
        assert_eq!(
            p(Mode::Nightly, true, 56, None, false, false)
                .unwrap()
                .rustflags,
            "-Zthreads=16"
        );
        // Appended to flags the environment already has; never twice, never over a choice of threads.
        assert_eq!(
            p(
                Mode::Nightly,
                true,
                8,
                Some("-C target-cpu=native"),
                false,
                false
            )
            .unwrap()
            .rustflags,
            "-C target-cpu=native -Zthreads=8"
        );
        assert_eq!(
            p(Mode::Nightly, true, 8, Some("-Zthreads=2"), false, false),
            None
        );
        // A config file's flags would be replaced by RUSTFLAGS: leave them alone; an environment value is merged.
        assert_eq!(p(Mode::Nightly, true, 8, None, false, true), None);
        assert!(p(Mode::Nightly, true, 8, Some("-Dwarnings"), false, true).is_some());
        assert_eq!(p(Mode::Nightly, true, 8, None, true, false), None);
        // Stable: only when asked, and then with the bootstrap variable.
        assert_eq!(p(Mode::Nightly, false, 8, None, false, false), None);
        assert_eq!(
            p(Mode::Stable, false, 8, None, false, false),
            Some(Plan {
                rustflags: "-Zthreads=8".into(),
                bootstrap: true
            })
        );
        // Off, or too few cores.
        assert_eq!(p(Mode::Off, true, 8, None, false, false), None);
        assert_eq!(p(Mode::Nightly, true, 2, None, false, false), None);
    }

    #[test]
    fn a_cargo_config_is_read_for_rustflags_not_for_comments() {
        assert!(text_sets_rustflags(
            "[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n"
        ));
        assert!(text_sets_rustflags(
            "[target.x86_64-unknown-linux-gnu]\nrustflags = [\"-C\", \"link-arg=-fuse-ld=lld\"]\n"
        ));
        assert!(!text_sets_rustflags(
            "# rustflags would go here\n[build]\njobs = 4\n"
        ));
        assert!(!text_sets_rustflags(""));
    }

    #[test]
    fn a_config_in_a_parent_folder_of_the_project_is_found() {
        let root = std::env::temp_dir().join(format!("rs_frontend_{}", std::process::id()));
        let proj = root.join("work/app");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(root.join("work/.cargo")).unwrap();
        std::fs::write(
            root.join("work/.cargo/config.toml"),
            "[build]\nrustflags = [\"-Dwarnings\"]\n",
        )
        .unwrap();
        let found = config_sets_rustflags(&proj);
        let _ = std::fs::remove_dir_all(&root);
        assert!(found);
    }

    /// End to end: a folder pinned to nightly by `rust-toolchain.toml` gets `-Zthreads` on its cargo command, one pinned to
    /// stable gets nothing.  Skips itself where rustup has no nightly toolchain (or there are fewer than 4 cores).
    #[test]
    #[ignore = "external: rustup nightly toolchain"]
    fn a_nightly_project_gets_the_flag_on_its_cargo_command_and_a_stable_one_does_not() {
        let root = std::env::temp_dir().join(format!("rs_frontend_apply_{}", std::process::id()));
        let (nightly, stable) = (root.join("nightly"), root.join("stable"));
        std::fs::create_dir_all(&nightly).unwrap();
        std::fs::create_dir_all(&stable).unwrap();
        std::fs::write(
            nightly.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"nightly\"\n",
        )
        .unwrap();
        std::fs::write(
            stable.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"stable\"\n",
        )
        .unwrap();
        let has_nightly = rustc_is_nightly(&nightly);
        let stable_is_stable = !rustc_is_nightly(&stable);
        let before = mode();
        set_mode(Mode::Nightly);
        let env_of = |dir: &Path| {
            let mut cmd = Command::new("cargo");
            apply(&mut cmd, dir);
            cmd.get_envs()
                .find(|(k, _)| *k == "RUSTFLAGS")
                .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };
        let (on_nightly, on_stable) = (env_of(&nightly), env_of(&stable));
        set_mode(before);
        let _ = std::fs::remove_dir_all(&root);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        if std::env::var_os("RUSTFLAGS").is_some()
            || std::env::var_os("CARGO_ENCODED_RUSTFLAGS").is_some()
            || std::env::var_os("CARGO_BUILD_RUSTFLAGS").is_some()
        {
            return; // the environment sets flags itself: the IDE leaves them alone, by design
        }
        if has_nightly && threads_for(cores).is_some() && !config_sets_rustflags(Path::new("/")) {
            assert_eq!(
                on_nightly.as_deref(),
                Some(format!("-Zthreads={}", threads_for(cores).unwrap()).as_str())
            );
        }
        if stable_is_stable {
            assert_eq!(on_stable, None);
        }
    }

    #[test]
    fn the_mode_round_trips() {
        let before = mode();
        for m in [Mode::Off, Mode::Stable, Mode::Nightly] {
            set_mode(m);
            assert_eq!(mode(), m);
        }
        set_mode(before);
    }
}
