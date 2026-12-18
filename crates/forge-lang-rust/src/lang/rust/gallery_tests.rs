//! The gallery and every-class sample projects (they need this language registered, since the handler names come from it).

use std::path::PathBuf;

use ccl::prelude::*;

#[test]
fn a_form_with_every_class_needs_their_features() {
    crate::register();
    let dir = std::env::temp_dir().join(format!("ccl-every-class-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // (Binding every event makes thousands of handler stubs: slow in a debug build.)
    let (rfm, features) = crate::designer::gallery::every_class_project(&dir, false);
    for f in [
        "numberbox",
        "searchbox",
        "dateedit",
        "calcedit",
        "hotkey",
        "comboex",
        "filteredit",
        "cardpanel",
        "pagelist",
        "categorypanel",
        "tabbar",
        "navpane",
        "buttonpanel",
        "wizard",
        "splitview",
        "captionpanel",
        "buttongroup",
        "pairsplitter",
        "embeddedform",
        "controllist",
        "toggleswitch",
        "activityindicator",
        "colorbutton",
        "markuplabel",
        "notifications",
        "std-actions",
        "app-events",
        "process",
        "fswatch",
        "ext-dialogs",
        "app-services",
        "file-storage",
        "print-preview",
        "image-svg",
        "db",
        "webview",
        "code-editor-core",
        "code-editor-rust",
        "undo",
        "native-notifications",
        "settings",
        "app-lifecycle",
        "log-view",
        "viewbox",
        "uniform-grid",
        "domainupdown",
        "animation",
        "help-provider",
        "chip",
        "badge",
        "avatar",
        "rating",
        "stepper",
        "breadcrumb",
        "skeleton",
        "empty-state",
        "command-palette",
        "lottie",
        "media-player",
    ] {
        assert!(features.contains(&f), "{f} not in {features:?}");
    }
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("\"std-actions\"") && manifest.contains("\"image-svg\""),
        "{manifest}"
    );
    let main = std::fs::read_to_string(dir.join("src").join("main.rs")).unwrap();
    assert!(
        main.contains("ccl::stdactns::register_classes(&mut app.classes);"),
        "{main}"
    );
    // It loads back without complaint (the handlers are not registered here).
    let text = std::fs::read_to_string(&rfm).unwrap();
    let mut app = App::headless();
    let r = ccl::rfm::load(&mut app, &text).unwrap();
    assert!(
        r.warnings.iter().all(|w| w.contains("is not registered")),
        "{:?}",
        r.warnings
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The project with every class and event builds: every handler stub
/// the designer writes compiles, with the features the form asks for.
/// `cargo test --lib every_class_project_builds -- --ignored`
/// (`CCL_EVERY_CLASS_DIR` keeps the project; `CCL_EVERY_CLASS_TARGET`
/// is its target folder).
#[test]
#[ignore = "external: cargo; slow build"]
fn every_class_project_builds() {
    crate::register();
    let dir = std::env::var_os("CCL_EVERY_CLASS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("ccl-every-class"));
    let _ = std::fs::remove_dir_all(dir.join("src"));
    crate::designer::gallery::every_class_project(&dir, true);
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

/// `cargo test -p forge-lang-rust --lib write_gallery -- --ignored` writes
/// `samples/gallery` (the sample in the repository is its output).  It lives here because the
/// handler names in the `.rfm` come from the registered language (the core has none in its own tests).
#[test]
#[ignore = "tool: writes samples/gallery"]
fn write_gallery() {
    crate::register();
    let dir = std::path::Path::new(ccl::SOURCE_DIR)
        .join("samples")
        .join("gallery");
    let _ = std::fs::remove_dir_all(dir.join("src"));
    crate::designer::gallery::gallery_sample(&dir).unwrap();
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let manifest = manifest
        .replace(
            &crate::designer::codegen::ccl_crate_dir(&crate::designer::codegen::ccl_path()),
            "../../crates/ccl",
        )
        .replace("name = \"gallery\"", "name = \"ccl-gallery\"");
    std::fs::write(
        dir.join("Cargo.toml"),
        manifest
            + "
[workspace]
",
    )
    .unwrap();
}
