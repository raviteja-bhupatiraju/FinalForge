//! Builds what the Rust project generators make with cargo (slow, external).  These lived in `forge-core`'s unit tests, where no
//! Rust code generation is registered, so the generated Cargo.toml was empty ("manifest is missing either a `[package]` or a
//! `[workspace]`"); here `register_languages` installs it first.
//!
//! `cargo nextest run -p final-forge --run-ignored ignored-only <name>`; `CCL_WIZARD_DIR` keeps the projects of the wizard and
//! application tests, `CCL_EVERY_CLASS_DIR`/`CCL_EVERY_CLASS_TARGET` place the gallery, `CCL_TEMPLATES=key,key` picks templates.

use final_forge::designer::apps::{self, AppTemplate};
use final_forge::designer::codegen;
use final_forge::designer::gallery::gallery_sample;
use final_forge::designer::templates::{self, Template};
use final_forge::designer::wizards::{self, Wizard};
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::var_os("CCL_WIZARD_DIR")
        .map_or_else(
            || std::env::temp_dir().join(format!("ccl-builds-{}", std::process::id())),
            PathBuf::from,
        )
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Builds and tests what the application templates make (`cargo test` of each).
#[test]
#[ignore = "external: cargo test of every application template"]
fn every_application_template_passes_cargo_test() {
    final_forge::register_languages();
    let target = std::env::temp_dir().join("ccl-apps-target");
    let mut failed = Vec::new();
    for t in AppTemplate::ALL {
        let dir = scratch(t.key());
        apps::create(t, &dir).unwrap();
        let out = std::process::Command::new("cargo")
            .args(["test", "--quiet"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target)
            .output()
            .unwrap();
        if !out.status.success() {
            failed.push(format!(
                "{t:?} ({}): {}",
                dir.display(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}

/// The gallery builds.
#[test]
#[ignore = "external: cargo build of the gallery"]
fn the_gallery_sample_passes_cargo_build() {
    final_forge::register_languages();
    let dir = std::env::var_os("CCL_EVERY_CLASS_DIR")
        .map(|d| PathBuf::from(d).join("gallery"))
        .unwrap_or_else(|| std::env::temp_dir().join("ccl-gallery-build"));
    let _ = std::fs::remove_dir_all(dir.join("src"));
    gallery_sample(&dir).unwrap();
    let target = std::env::var_os("CCL_EVERY_CLASS_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("ccl-every-class-target"));
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Builds what the wizards make (`cargo build` of each).
#[test]
#[ignore = "external: cargo build of the wizards' projects"]
fn every_project_wizard_output_passes_cargo_build() {
    final_forge::register_languages();
    let build = |dir: &Path| {
        let out = std::process::Command::new("cargo")
            .args(["build", "--quiet"])
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}: {}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let dir = scratch("mdi-built");
    wizards::mdi_application(&dir).unwrap();
    wizards::add_unit_to_project(&dir, Wizard::Form).unwrap();
    wizards::add_unit_to_project(&dir, Wizard::DataModule).unwrap();
    wizards::add_unit_to_project(&dir, Wizard::Frame).unwrap();
    build(&dir);
    let pkg = scratch("pkg-built");
    wizards::dynamic_package(&pkg).unwrap();
    build(&pkg);
}

/// Makes every template and builds it with cargo, testing those whose tests need nothing but cargo (needs the network and a
/// long while; `CCL_TEMPLATES=key,key` for only some).
#[test]
#[ignore = "external: cargo test of every template"]
fn every_template_passes_cargo_test() {
    final_forge::register_languages();
    let only = std::env::var("CCL_TEMPLATES").ok();
    let base = std::env::temp_dir().join(format!("ccl-templates-{}", std::process::id()));
    let cargo = |dir: &Path, args: &[&str]| {
        std::process::Command::new("cargo")
            .args(args)
            .current_dir(dir)
            .env("CARGO_TARGET_DIR", base.join("target"))
            .output()
            .unwrap()
    };
    let mut failed = Vec::new();
    for t in Template::ALL {
        if only
            .as_deref()
            .is_some_and(|o| !o.split(',').any(|k| k.trim() == t.key()))
        {
            continue;
        }
        let dir = base.join(format!("t-{}", t.key().replace('_', "-")));
        let main = templates::create(t, &dir).unwrap();
        assert!(main.is_file(), "{t:?}");
        // No Python, Node or wasm target needed to check the code (nothing is linked); the benchmarks run once each as tests.
        let args: &[&str] = match t {
            Template::CDynamicLibrary
            | Template::PyO3Extension
            | Template::WasmLibrary
            | Template::NodeAddon
            | Template::LuaModule => &["check"],
            Template::Benchmarks => &["test", "--all-targets"],
            Template::PluginHost => &["test", "--workspace"],
            _ => &["test"],
        };
        let out = cargo(&dir, args);
        let mut ok = out.status.success();
        let mut why = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if ok && t == Template::CbindgenLibrary {
            let h = std::fs::read_to_string(dir.join("include").join(format!(
                "{}.h",
                codegen::package_name(&dir).replace('-', "_")
            )))
            .unwrap_or_default();
            ok = h.contains("point_distance");
            why = format!("the header: {h}");
        }
        if ok && t == Template::PluginHost {
            // The host finds the plugin cargo built beside it.
            let run = cargo(&dir, &["run", "--quiet", "--", "Tester"]);
            let text = String::from_utf8_lossy(&run.stdout).to_string();
            ok = text.contains("greeter: Hello, Tester!");
            why = format!("{text}{}", String::from_utf8_lossy(&run.stderr));
        }
        eprintln!("{}: {}", t.key(), if ok { "ok" } else { "FAILED" });
        if !ok {
            failed.push(format!("{t:?}: {why}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    let _ = std::fs::remove_dir_all(&base);
}
