//! Copying a project to a new folder renames it after the folder and leaves `target` behind
//! (C library, PyO3 extension and dynamic package templates).

#[test]
fn a_scratch_project_saved_elsewhere_is_renamed_after_its_folder() {
    final_forge::register_languages();
    use final_forge::designer::{codegen, templates, wizards};
    let base = std::env::temp_dir().join(format!("ccl_copy_project_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for (i, make) in [
        (|d: &std::path::Path| {
            templates::create(templates::Template::CDynamicLibrary, d).map(|_| ())
        }) as fn(&std::path::Path) -> std::io::Result<()>,
        |d| templates::create(templates::Template::PyO3Extension, d).map(|_| ()),
        |d| wizards::dynamic_package(d).map(|_| ()),
    ]
    .into_iter()
    .enumerate()
    {
        let from = base.join(i.to_string()).join("project1");
        let to = base.join(i.to_string()).join("My App");
        make(&from).unwrap();
        std::fs::create_dir_all(from.join("target")).unwrap();
        let moved = codegen::copy_project(&from, &to).unwrap();
        assert!(!to.join("target").exists(), "what cargo built stays behind");
        assert!(moved.iter().all(|(_, n)| n.starts_with(&to)));
        let manifest = std::fs::read_to_string(to.join("Cargo.toml")).unwrap();
        assert!(
            manifest.contains("name = \"my-app\"") && !manifest.contains("project1"),
            "{manifest}"
        );
        match i {
            0 => assert!(to.join("include").join("my_app.h").is_file()),
            1 => {
                assert!(
                    manifest.contains("name = \"my_app\""),
                    "[lib] takes the identifier: {manifest}"
                );
                assert!(
                    std::fs::read_to_string(to.join("src").join("lib.rs"))
                        .unwrap()
                        .contains("my_app")
                );
            }
            _ => assert!(to.join("my-app.rpk").is_file()),
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
