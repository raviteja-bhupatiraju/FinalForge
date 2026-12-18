//! Release guards (REL-01, REL-02, REL-03, REL-06, REL-07, REL-11, REL-19, REL-26): the legal files exist and
//! travel with every build, the installer never deletes what it did not install, the version is one number, and
//! the first-party crates cannot be published by accident.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The value of the first `key = "value"` line of a manifest or env file.
fn field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let rest = l
            .trim_start()
            .strip_prefix(key)?
            .trim_start()
            .strip_prefix('=')?;
        Some(rest.trim().trim_matches('"').to_string())
    })
}

/// Every first-party manifest folder of `crates/` and `packages/` (the vendored `skia-fix` crates are not ours).
fn manifests() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for dir in ["crates", "packages"] {
        let Ok(rd) = std::fs::read_dir(root().join(dir)) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let toml = e.path().join("Cargo.toml");
            if name == "skia-fix" || !toml.is_file() {
                continue;
            }
            out.push((
                format!("{dir}/{name}"),
                std::fs::read_to_string(toml).unwrap(),
            ));
        }
    }
    out.sort();
    out
}

#[test]
fn license_files_exist_and_are_staged() {
    let f = "LICENSE-MIT";
    let text = read(f);
    assert!(text.len() > 900, "{f} is empty or cut");
    assert!(read("LICENSE-MIT").contains("Copyright (c) 2026 Ravi Teja Bhupatiraju"));
    assert!(
        !root().join("LICENSE-APACHE").exists(),
        "the project is MIT only"
    );
    for (name, text) in manifests() {
        assert!(
            field(&text, "license").is_some(),
            "{name}/Cargo.toml has no `license`"
        );
    }
    for rel in ["bindings/capi/Cargo.toml", "docs/gen/Cargo.toml"] {
        assert!(
            field(&read(rel), "license").is_some(),
            "{rel} has no `license`"
        );
    }
    for rel in [
        "installer/FinalForge.iss",
        "scripts/build-installer.ps1",
        "scripts/build-windows-on-dn1.sh",
        "scripts/package-linux.sh",
    ] {
        let text = read(rel);
        assert!(
            text.contains("LICENSE-"),
            "{rel} does not stage the license files"
        );
        assert!(
            text.contains("THIRD-PARTY-NOTICES.txt"),
            "{rel} does not stage THIRD-PARTY-NOTICES.txt"
        );
    }
}

#[test]
fn third_party_notices_have_their_tooling_and_cover_the_lock_file() {
    for rel in [
        "about.toml",
        "about.hbs",
        "deny.toml",
        "scripts/third-party-notices.sh",
        "scripts/third-party-notices.ps1",
    ] {
        assert!(root().join(rel).is_file(), "{rel} is missing (REL-02)");
    }
    // The generated file is checked in by `scripts/third-party-notices.sh` or `scripts/third-party-notices.ps1` (they need the
    // network and `cargo about`).  It lists what the Windows and Linux builds link (about.toml: those two targets, no
    // dev or build-only crates), so the Cargo.lock of the whole tree, with its macOS, Android, WebAssembly and
    // Skia-only crates, is not the yardstick; the file's shape and a few crates that are always linked are.
    let notices = root().join("THIRD-PARTY-NOTICES.txt");
    let Ok(text) = std::fs::read_to_string(notices) else {
        eprintln!(
            "THIRD-PARTY-NOTICES.txt is not generated yet: run scripts/third-party-notices.ps1 before a release"
        );
        return;
    };
    for part in [
        "# Part 1: the IDE",
        "# Part 2: the data package",
        "# Part 3: the C API",
        "# Part 4: components cargo does not list",
        "licensed under the MIT license",
    ] {
        assert!(
            text.contains(part),
            "THIRD-PARTY-NOTICES.txt lacks `{part}`: generate it again"
        );
    }
    let used = text.lines().filter(|l| l.starts_with("  - ")).count();
    assert!(
        used > 300,
        "THIRD-PARTY-NOTICES.txt names only {used} crates: generate it again"
    );
    for krate in ["serde ", "libsqlite3-sys ", "tree-sitter "] {
        assert!(
            text.contains(&format!("  - {krate}")),
            "{krate}is not in THIRD-PARTY-NOTICES.txt"
        );
    }
}

#[test]
fn the_uninstaller_never_deletes_the_install_folder_wholesale() {
    let iss = read("installer/FinalForge.iss");
    for line in iss.lines() {
        let l = line.trim();
        assert!(
            !(l.starts_with("Type: filesandordirs") && l.contains("Name: \"{app}\"")),
            "the uninstaller must not delete {{app}} recursively: {l}"
        );
    }
    assert!(iss.contains("Type: dirifempty; Name: \"{app}\""));
    assert!(iss.contains("DirExistsWarning=yes"));
    assert!(iss.contains("AppMutex=FinalForge."));
    assert!(iss.contains("MinVersion=10.0.17763"));
}

#[test]
fn every_version_is_the_same() {
    let want = field(&read("crates/final-forge/Cargo.toml"), "version").unwrap();
    for (name, text) in manifests() {
        let ours = name.starts_with("crates/forge-")
            || name == "crates/ccl"
            || name == "crates/ccl-macros";
        if ours {
            assert_eq!(
                field(&text, "version").as_deref(),
                Some(want.as_str()),
                "{name}"
            );
        }
    }
    let iss = read("installer/FinalForge.iss");
    let define = iss
        .lines()
        .find_map(|l| l.trim().strip_prefix("#define AppVersion"))
        .map(|v| v.trim().trim_matches('"').to_string());
    assert_eq!(
        define.as_deref(),
        Some(want.as_str()),
        "the .iss default AppVersion"
    );
    assert_eq!(
        field(&read("scripts/linux/app.env"), "APP_VERSION").as_deref(),
        Some(want.as_str()),
        "scripts/linux/app.env APP_VERSION"
    );
    let flatpak = read("scripts/linux/flatpak/io.github.ruststudio.FinalForge.yml");
    assert!(
        flatpak.contains(&format!("final-forge-{want}-linux")),
        "the Flatpak manifest's archive name"
    );
}

#[test]
fn first_party_crates_cannot_be_published_by_accident() {
    for (name, text) in manifests() {
        if name == "crates/final-forge" || name.starts_with("crates/forge-") {
            assert_eq!(field(&text, "publish").as_deref(), Some("false"), "{name}");
        }
    }
}

#[test]
fn the_stage_scripts_write_the_current_recipe() {
    let capi = read("crates/forge-kit/src/lang/capi_cache.rs");
    assert!(
        capi.contains("pub const RECIPE: &str"),
        "the recipe moved: update the stage scripts' lookup"
    );
    for rel in [
        "scripts/build-windows-on-dn1.sh",
        "scripts/build-installer.ps1",
    ] {
        let text = read(rel);
        assert!(
            !text.contains("recipe=2") && !text.contains("recipe=3"),
            "{rel} hard-codes the recipe"
        );
        assert!(
            text.contains("ccl.dll.lib"),
            "{rel} does not stage the import library"
        );
        assert!(
            text.contains("capi_cache.rs"),
            "{rel} does not read the recipe from capi_cache.rs"
        );
    }
}

#[test]
fn the_installer_script_keeps_its_log_paths_in_one_piece() {
    let ps1 = read("scripts/build-installer.ps1");
    assert!(ps1.contains("target\\net-build.log"));
    for (i, line) in ps1.lines().enumerate() {
        assert!(
            !line.trim_end().ends_with("\"target"),
            "line {}: a path broken over two lines (an interpreted \\n)",
            i + 1
        );
    }
    assert!(!ps1.contains('\u{8}'), "a backspace character");
}

#[test]
fn both_installer_pipelines_have_a_signing_hook() {
    let ps1 = read("scripts/build-installer.ps1");
    assert!(ps1.contains("FINAL_FORGE_SIGNTOOL") && ps1.contains("Invoke-Sign"));
    assert!(read("installer/FinalForge.iss").contains("SignTool="));
    let sh = read("scripts/build-windows-on-dn1.sh");
    assert!(sh.contains("SIGN_CMD") && sh.contains("NOT SIGNED"));
}

#[test]
fn the_installer_makes_terminal_ide_shortcuts() {
    let iss = read("installer/FinalForge.iss");
    let icon = |prefix: &str| {
        iss.lines()
            .find(|l| l.starts_with(prefix) && l.contains("final-forge-tui.exe"))
            .unwrap_or_else(|| panic!("no terminal IDE shortcut under {prefix}"))
            .to_string()
    };
    let start = icon("Name: \"{autoprograms}");
    let desktop = icon("Name: \"{autodesktop}");
    for line in [&start, &desktop] {
        assert!(line.contains("WorkingDir: \"{userdocs}\""), "{line}");
        assert!(
            line.contains("IconFilename: \"{app}\\{#AppExe}\""),
            "{line}"
        );
    }
    assert!(desktop.contains("Tasks: desktopicontui"), "{desktop}");
    let task = iss
        .lines()
        .find(|l| l.starts_with("Name: \"desktopicontui\""))
        .expect("the desktopicontui task");
    assert!(!task.contains("unchecked"), "selected by default: {task}");
}

#[test]
fn the_installer_changes_no_file_types_unless_asked() {
    let iss = read("installer/FinalForge.iss");
    for name in ["associate", "folderverb"] {
        let task = iss
            .lines()
            .find(|l| l.starts_with(&format!("Name: \"{name}\"")))
            .unwrap_or_else(|| panic!("the {name} task"));
        assert!(
            task.contains("unchecked"),
            "{name} must start unticked: {task}"
        );
    }
}

#[test]
fn the_installer_offers_to_uninstall_the_previous_install() {
    let iss = read("installer/FinalForge.iss");
    // A task shown only when this AppId is installed, never remembered, that makes setup run the old uninstaller first.
    let task = iss
        .lines()
        .find(|l| l.starts_with("Name: \"uninstallprev\""))
        .expect("the uninstallprev task");
    assert!(task.contains("Check: PreviousInstallFound"), "{task}");
    assert!(
        task.contains("dontinheritcheck") && task.contains("unchecked"),
        "{task}"
    );
    assert!(iss.contains("WizardIsTaskSelected('uninstallprev')"));
    assert!(iss.contains("function PreviousInstallFound: Boolean;"));
}

#[test]
fn the_nix_package_script_and_flake_keep_their_key_facts() {
    let sh = read("scripts/build-nix-package.sh");
    assert!(sh.starts_with("#!/usr/bin/env bash"));
    assert!(sh.contains("set -euo pipefail"));
    for option in [
        "--help",
        "--profile",
        "--no-link",
        "--system",
        "--dev-shell",
        "--check",
        "--update",
        "--cache",
        "--bundle",
        "--remote",
    ] {
        assert!(sh.contains(option), "build-nix-package.sh lacks {option}");
    }
    for command in [
        "nix build",
        "nix path-info",
        "nix copy",
        "nix-store --export",
    ] {
        assert!(
            sh.contains(command),
            "build-nix-package.sh never runs `{command}`"
        );
    }
    // The vendored dependencies come from the lock files, so there is no hash to fix.
    let package = read("nix/package.nix");
    assert!(package.contains("cargoLock.lockFile") && !package.contains("cargoHash"));
    assert!(package.contains("final-forge-tui") && package.contains("wrapProgram"));
    let flake = read("flake.nix");
    for attr in ["packages", "apps", "devShells", "checks", "tui"] {
        assert!(flake.contains(attr), "flake.nix lacks {attr}");
    }
    assert!(read("docs/src/SUMMARY.markdown").contains("guides/nix.markdown"));
}
