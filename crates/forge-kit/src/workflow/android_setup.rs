//! What an Android app needs on this machine, checked before the build instead of discovered from a failing
//! script: the Rust target of each CPU the app will run on (the emulator's or the device's), cargo-ndk, and the
//! SDK's NDK, build-tools and platform.  What Final Forge can fetch itself (the Rust targets, cargo-ndk) comes with
//! a command; the SDK parts say which package to install.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::android::CommandLine;

/// The platform `build-android` compiles against (its `-Platform` default).
pub const PLATFORM: &str = "android-34";
/// The CPUs a new project builds for: the emulator on a PC and a phone.
pub const DEFAULT_ABIS: [&str; 2] = ["x86_64", "arm64-v8a"];

/// The Rust target of an Android ABI.
pub fn rust_target(abi: &str) -> Option<&'static str> {
    match abi.trim() {
        "arm64-v8a" => Some("aarch64-linux-android"),
        "x86_64" => Some("x86_64-linux-android"),
        "armeabi-v7a" => Some("armv7-linux-androideabi"),
        "x86" => Some("i686-linux-android"),
        _ => None,
    }
}

/// How an ABI reads to a novice: the CPU family and who has it.
pub fn abi_label(abi: &str) -> String {
    match abi.trim() {
        "arm64-v8a" => "ARM 64-bit (phones; ARM emulators)".into(),
        "x86_64" => "x86 64-bit (emulators on a PC)".into(),
        "armeabi-v7a" => "ARM 32-bit (older phones)".into(),
        "x86" => "x86 32-bit (older emulators)".into(),
        other => other.to_string(),
    }
}

/// The ABI of the virtual device `avd`, read from its `config.ini` (`abi.type=`, else `hw.cpu.arch=`).
pub fn avd_abi(avd: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut dirs = Vec::new();
    if let Some(d) = env("ANDROID_AVD_HOME").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    if let Some(d) = env("ANDROID_USER_HOME").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("avd"));
    }
    if let Some(h) = env("USERPROFILE")
        .or_else(|| env("HOME"))
        .filter(|d| !d.is_empty())
    {
        dirs.push(PathBuf::from(h).join(".android").join("avd"));
    }
    dirs.iter().find_map(|d| {
        std::fs::read_to_string(d.join(format!("{avd}.avd")).join("config.ini"))
            .ok()
            .and_then(|t| abi_of_config(&t))
    })
}

/// The ABI a virtual device's `config.ini` names.
pub fn abi_of_config(text: &str) -> Option<String> {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix(key)?
                    .trim_start()
                    .strip_prefix('=')
                    .map(|v| v.trim().to_string())
            })
            .filter(|v| !v.is_empty())
    };
    value("abi.type").or_else(|| {
        value("hw.cpu.arch").map(|a| match a.as_str() {
            "arm64" => "arm64-v8a".to_string(),
            "arm" => "armeabi-v7a".to_string(),
            "x86_64" => "x86_64".to_string(),
            _ => "x86".to_string(),
        })
    })
}

/// What is installed (`probe` reads it; tests make it up).
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub sdk: Option<PathBuf>,
    pub ndk: bool,
    pub build_tools: bool,
    pub platform: bool,
    pub cargo_ndk: bool,
    /// The SDK's `sdkmanager`, when the command line tools are installed: it installs the SDK parts.
    pub sdkmanager: Option<PathBuf>,
    /// `None`: `rustup` is not there.
    pub rust_targets: Option<Vec<String>>,
}

/// One thing the build needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub what: String,
    pub ok: bool,
    /// Final Forge can install it: the command.
    pub fix: Option<CommandLine>,
    /// Otherwise, how to get it.
    pub hint: String,
}

/// The needs of an app for `abis`, in the order a novice meets them.
pub fn needs(f: &Facts, abis: &[String]) -> Vec<Need> {
    let mut out = Vec::new();
    let manual = |what: &str, ok: bool, hint: String| Need {
        what: what.to_string(),
        ok,
        fix: None,
        hint,
    };
    out.push(manual("Android SDK", f.sdk.is_some(), "Install Android Studio (or the command line tools from developer.android.com/studio) and set ANDROID_SDK_ROOT to the SDK folder.".into()));
    // An SDK part: installed with `sdkmanager` when the command line tools are there, else the hint says where.
    let package = |what: &str, ok: bool, p: &str| Need {
        what: what.to_string(),
        ok,
        fix: (!ok)
            .then(|| f.sdkmanager.clone())
            .flatten()
            .map(|m| CommandLine {
                program: m,
                args: vec!["--install".into(), p.to_string()],
                env: Vec::new(),
            }),
        hint: format!(
            "In Android Studio: Settings > Languages & Frameworks > Android SDK, tick \"{p}\"."
        ),
    };
    out.push(package("Android NDK", f.ndk, "ndk;26.1.10909125"));
    out.push(package(
        "Android build-tools",
        f.build_tools,
        "build-tools;34.0.0",
    ));
    out.push(package(
        &format!("Android platform {PLATFORM}"),
        f.platform,
        &format!("platforms;{PLATFORM}"),
    ));
    let rustup = PathBuf::from("rustup");
    match &f.rust_targets {
        None => out.push(manual(
            "Rust (rustup)",
            false,
            "Install Rust from rustup.rs.".into(),
        )),
        Some(have) => {
            for abi in abis {
                let Some(t) = rust_target(abi) else { continue };
                let ok = have.iter().any(|h| h == t);
                out.push(Need {
                    what: format!("Rust target {t}  ({})", abi_label(abi)),
                    ok,
                    fix: (!ok).then(|| CommandLine {
                        program: rustup.clone(),
                        args: vec!["target".into(), "add".into(), t.into()],
                        env: Vec::new(),
                    }),
                    hint: String::new(),
                });
            }
        }
    }
    out.push(Need {
        what: "cargo-ndk  (builds Rust for Android)".into(),
        ok: f.cargo_ndk,
        fix: (!f.cargo_ndk).then(|| CommandLine {
            program: PathBuf::from("cargo"),
            args: vec!["install".into(), "cargo-ndk".into()],
            env: Vec::new(),
        }),
        hint: String::new(),
    });
    out
}

/// The commands that install what is missing and can be installed.
pub fn fixes(needs: &[Need]) -> Vec<CommandLine> {
    needs
        .iter()
        .filter(|n| !n.ok)
        .filter_map(|n| n.fix.clone())
        .collect()
}

/// Whether anything is missing that has no command (the SDK parts).
pub fn manual_missing(needs: &[Need]) -> bool {
    needs.iter().any(|n| !n.ok && n.fix.is_none())
}

/// The checklist as text: a line per need, what to do under the missing ones.
pub fn report(needs: &[Need]) -> String {
    let mut s = String::new();
    for n in needs {
        s.push_str(&format!(
            "{}  {}\n",
            if n.ok { "[x]" } else { "[ ]" },
            n.what
        ));
        if !n.ok {
            if n.fix.is_some() {
                s.push_str("      Final Forge can install this.\n");
            } else if !n.hint.is_empty() {
                s.push_str(&format!("      {}\n", n.hint));
            }
        }
    }
    s
}

// ---- making an emulator ----------------------------------------------------------------------

/// The device kinds the "Create Android Emulator" wizard offers: (what the user reads, avdmanager's device id).
pub const PROFILES: [(&str, &str); 3] = [
    ("Phone (Pixel 7)", "pixel_7"),
    ("Small phone (Pixel 3a)", "pixel_3a"),
    ("Tablet (Pixel Tablet)", "pixel_tablet"),
];
/// The Android versions offered, the recommended first.
pub const API_LEVELS: [(u32, &str); 3] = [
    (34, "Android 14 (API 34), recommended"),
    (35, "Android 15 (API 35)"),
    (33, "Android 13 (API 33)"),
];

/// The ABI an emulator for this computer must have: an emulator of another CPU is far too slow to use.
pub fn host_abi() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64-v8a"
    } else {
        "x86_64"
    }
}

/// The SDK package of the system image of `api` for `abi`.
pub fn image_package(api: u32, abi: &str) -> String {
    format!("system-images;android-{api};google_apis;{abi}")
}

/// The name a new emulator gets.
pub fn new_avd_name(profile_id: &str, api: u32) -> String {
    let words: Vec<String> = profile_id
        .split('_')
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect();
    format!("FinalForge_{}_API_{api}", words.join("_"))
}

/// A command line tool of the SDK's command line tools (`sdkmanager`, `avdmanager`).
pub fn cmdline_tool(sdk: &Path, name: &str) -> PathBuf {
    sdk.join("cmdline-tools")
        .join("latest")
        .join("bin")
        .join(if cfg!(windows) {
            format!("{name}.bat")
        } else {
            name.to_string()
        })
}

/// `script` run by the system's shell (the tools ask questions; the script answers them).
fn shell(script: String) -> CommandLine {
    if cfg!(windows) {
        CommandLine {
            program: PathBuf::from("cmd.exe"),
            args: vec!["/c".into(), script],
            env: Vec::new(),
        }
    } else {
        CommandLine {
            program: PathBuf::from("sh"),
            args: vec!["-c".into(), script],
            env: Vec::new(),
        }
    }
}

/// What makes the emulator: accept the SDK licenses, download the system image, create the virtual device.  Returns
/// its name and the commands.
pub fn create_avd_commands(
    sdk: &Path,
    profile_id: &str,
    api: u32,
    abi: &str,
) -> (String, Vec<CommandLine>) {
    let name = new_avd_name(profile_id, api);
    let pkg = image_package(api, abi);
    let (sdkm, avdm) = (
        cmdline_tool(sdk, "sdkmanager"),
        cmdline_tool(sdk, "avdmanager"),
    );
    let q = |p: &Path| {
        if cfg!(windows) {
            format!("\"{}\"", p.display())
        } else {
            format!("'{}'", p.display())
        }
    };
    let (licenses, create) = if cfg!(windows) {
        (
            format!(
                "(for /L %i in (1,1,60) do @echo y)| {} --licenses",
                q(&sdkm)
            ),
            format!(
                "echo no| {} create avd -n {name} -k \"{pkg}\" -d {profile_id} --force",
                q(&avdm)
            ),
        )
    } else {
        (
            format!("yes | {} --licenses", q(&sdkm)),
            format!(
                "echo no | {} create avd -n {name} -k '{pkg}' -d {profile_id} --force",
                q(&avdm)
            ),
        )
    };
    let install = CommandLine {
        program: sdkm,
        args: vec!["--install".into(), pkg],
        env: Vec::new(),
    };
    (name, vec![shell(licenses), install, shell(create)])
}

/// The SDK's folders and the Rust tools as they are now.
pub fn probe(sdk: Option<&Path>) -> Facts {
    let has_child = |dir: PathBuf| std::fs::read_dir(dir).is_ok_and(|mut d| d.any(|e| e.is_ok()));
    let ndk = std::env::var_os("ANDROID_NDK_HOME").is_some_and(|p| Path::new(&p).is_dir())
        || sdk.is_some_and(|s| has_child(s.join("ndk")));
    let run = |program: &str, args: &[&str]| -> Option<String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(path) = crate::toolchain::path_with_cargo_bin() {
            cmd.env("PATH", path);
        }
        crate::workflow::hide_console(&mut cmd);
        let o = cmd.output().ok()?;
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    Facts {
        sdk: sdk.map(Path::to_path_buf),
        ndk,
        build_tools: sdk.is_some_and(|s| has_child(s.join("build-tools"))),
        platform: sdk.is_some_and(|s| s.join("platforms").join(PLATFORM).is_dir()),
        cargo_ndk: run("cargo", &["ndk", "--version"]).is_some(),
        sdkmanager: sdk
            .map(|s| {
                s.join("cmdline-tools")
                    .join("latest")
                    .join("bin")
                    .join(if cfg!(windows) {
                        "sdkmanager.bat"
                    } else {
                        "sdkmanager"
                    })
            })
            .filter(|p| p.is_file()),
        rust_targets: run("rustup", &["target", "list", "--installed"]).map(|t| {
            t.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            sdk: Some(PathBuf::from("/sdk")),
            ndk: true,
            build_tools: true,
            platform: true,
            cargo_ndk: true,
            sdkmanager: None,
            rust_targets: Some(vec!["x86_64-pc-windows-msvc".into()]),
        }
    }

    #[test]
    fn an_abi_has_a_rust_target() {
        assert_eq!(rust_target("arm64-v8a"), Some("aarch64-linux-android"));
        assert_eq!(rust_target("x86_64"), Some("x86_64-linux-android"));
        assert_eq!(rust_target("mips"), None);
    }

    #[test]
    fn the_cpu_of_a_virtual_device_is_read_from_its_config() {
        assert_eq!(
            abi_of_config("hw.ramSize=2048\nabi.type = arm64-v8a\nhw.cpu.arch=arm64\n").as_deref(),
            Some("arm64-v8a")
        );
        assert_eq!(
            abi_of_config("hw.cpu.arch=x86_64\n").as_deref(),
            Some("x86_64")
        );
        assert_eq!(
            abi_of_config("hw.cpu.arch=arm\n").as_deref(),
            Some("armeabi-v7a")
        );
        assert_eq!(abi_of_config("hw.ramSize=2048\n"), None);
    }

    #[test]
    fn missing_rust_targets_and_cargo_ndk_come_with_commands() {
        let mut f = facts();
        f.cargo_ndk = false;
        let n = needs(&f, &["x86_64".into(), "arm64-v8a".into()]);
        let fixes = fixes(&n);
        let lines: Vec<String> = fixes
            .iter()
            .map(|c| format!("{} {}", c.program.display(), c.args.join(" ")))
            .collect();
        assert_eq!(
            lines,
            [
                "rustup target add x86_64-linux-android",
                "rustup target add aarch64-linux-android",
                "cargo install cargo-ndk"
            ]
        );
        assert!(!manual_missing(&n));
    }

    #[test]
    fn what_is_installed_is_ticked_and_the_sdk_parts_say_how() {
        let mut f = facts();
        f.rust_targets = Some(vec!["aarch64-linux-android".into()]);
        f.ndk = false;
        let n = needs(&f, &["arm64-v8a".into()]);
        assert!(fixes(&n).is_empty());
        assert!(manual_missing(&n));
        let text = report(&n);
        assert!(
            text.contains("[x]  Rust target aarch64-linux-android"),
            "{text}"
        );
        assert!(
            text.contains("[ ]  Android NDK") && text.contains("ndk;26.1.10909125"),
            "{text}"
        );
    }

    #[test]
    fn sdk_parts_are_installed_with_sdkmanager_when_it_is_there() {
        let mut f = facts();
        f.platform = false;
        f.sdkmanager = Some(PathBuf::from("/sdk/cmdline-tools/latest/bin/sdkmanager"));
        let n = needs(&f, &[]);
        let lines: Vec<String> = fixes(&n).iter().map(|c| c.args.join(" ")).collect();
        assert_eq!(lines, ["--install platforms;android-34"]);
        assert!(!manual_missing(&n));
    }

    #[test]
    fn an_emulator_is_made_for_this_computers_cpu() {
        assert_eq!(
            image_package(34, "x86_64"),
            "system-images;android-34;google_apis;x86_64"
        );
        assert_eq!(new_avd_name("pixel_7", 34), "FinalForge_Pixel_7_API_34");
        assert_eq!(
            new_avd_name("_pixel__7_", 34),
            "FinalForge__Pixel__7__API_34"
        );
        assert_eq!(
            new_avd_name("\u{e9}cran", 34),
            "FinalForge_\u{c9}cran_API_34"
        );
        let (name, cmds) = create_avd_commands(Path::new("/sdk"), "pixel_7", 34, "x86_64");
        assert_eq!(name, "FinalForge_Pixel_7_API_34");
        assert_eq!(cmds.len(), 3);
        let text: Vec<String> = cmds.iter().map(|c| c.args.join(" ")).collect();
        assert!(text[0].contains("--licenses"), "{text:?}");
        assert!(
            text[1].contains("--install")
                && text[1].contains("system-images;android-34;google_apis;x86_64"),
            "{text:?}"
        );
        assert!(
            text[2].contains("create avd -n FinalForge_Pixel_7_API_34")
                && text[2].contains("-d pixel_7")
                && text[2].contains("--force"),
            "{text:?}"
        );
        assert!(["x86_64", "arm64-v8a"].contains(&host_abi()));
    }

    #[test]
    fn without_rustup_nothing_can_be_installed() {
        let mut f = facts();
        f.rust_targets = None;
        let n = needs(&f, &["arm64-v8a".into()]);
        assert!(fixes(&n).is_empty() && manual_missing(&n));
    }
}
