//! The files of a project that Final Forge writes itself (`.forge/debug.json`, the workspace file, connection
//! definitions, the assistant's settings, diagrams, the manifest) are replaced in one step and keep their permissions.

use std::path::{Path, PathBuf};

use ccl::db::conndefs as rdefs;
use final_forge::ai::permissions::Permissions;
use final_forge::debug::breakpoints::DebugState;
use final_forge::deploy::settings::{self as installer, InstallerSettings};
use final_forge::designer::assistant::AssistantConfig;
use final_forge::designer::conndefs::{self, ConnectionDef};
use final_forge::designer::dbmodule::ErdFile;
use final_forge::designer::ide::features::dbmodel::file::ModelFile;
use final_forge::designer::roots::Workspace;
use final_forge::designer::uml::diagram::{DiagramDoc, DiagramKind};
use final_forge::sqltools::dialect::Dialect;

/// A kind of project file: its path in the project, its text before, and what saves it.
type Case = (&'static str, &'static str, fn(&Path, &Path));

const CASES: &[Case] = &[
    (".forge/debug.json", "{}", |root, _| {
        let mut st = DebugState::default();
        st.watches.push("x".into());
        st.save(root).unwrap();
    }),
    ("app.code-workspace", "{}", |root, file| {
        Workspace::single(root).save(file).unwrap()
    }),
    (".forge/connections.toml", "", |_, file| {
        let def = ConnectionDef {
            name: "main".into(),
            engine: "sqlite".into(),
            ..Default::default()
        };
        conndefs::write(file, &[def]).unwrap()
    }),
    ("connections.toml", "", |_, file| {
        let def = rdefs::ConnectionDef {
            name: "main".into(),
            ..Default::default()
        };
        rdefs::save_file(file, &[def]).unwrap()
    }),
    ("assistant.txt", "", |_, file| {
        AssistantConfig::load(file).save(file).unwrap()
    }),
    ("permissions.txt", "", |root, file| {
        Permissions::load(file.to_path_buf()).allow(root, "run_command")
    }),
    ("classes.uml", "", |_, file| {
        DiagramDoc::new(DiagramKind::Class, "Classes")
            .save(file)
            .unwrap()
    }),
    ("shop.erd", "", |_, file| {
        ErdFile::new("shop").save(file).unwrap()
    }),
    ("shop.dbmodel", "", |_, file| {
        ModelFile::new("shop", Dialect::Postgres)
            .save(file)
            .unwrap()
    }),
    ("Cargo.toml", "[package]\nname = \"a\"\n", |root, _| {
        let settings = InstallerSettings {
            app_name: "App".into(),
            ..Default::default()
        };
        installer::save(root, "rust", &settings)
            .map(|_| ())
            .unwrap()
    }),
];

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_saves_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".forge")).unwrap();
    dir
}

/// A second name of the old file keeps the old text: the new one was written beside it and renamed over it.
#[cfg(unix)]
#[test]
fn project_files_are_replaced_in_one_step_and_keep_their_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mut wrong = Vec::new();
    for (i, (name, before, save)) in CASES.iter().enumerate() {
        let root = scratch(&i.to_string());
        let (file, twin) = (root.join(name), root.join("twin"));
        std::fs::write(&file, before).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::hard_link(&file, &twin).unwrap();
        save(&root, &file);
        assert_ne!(
            std::fs::read_to_string(&file).unwrap(),
            *before,
            "{name} was saved"
        );
        if std::fs::read_to_string(&twin).unwrap() != *before {
            wrong.push(format!("{name}: written in place"));
        }
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        if mode != 0o600 {
            wrong.push(format!("{name}: mode {mode:o}"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The modules that save those files (and edit existing manifests) have no plain `fs::write` outside their tests.
#[test]
fn the_savers_of_project_files_do_not_write_in_place() {
    const SAVERS: &[&str] = &[
        "forge-core/src/ai/permissions.rs",
        "forge-core/src/designer/assistant.rs",
        "forge-core/src/designer/conndefs.rs",
        "forge-core/src/designer/dbmodule.rs",
        "forge-core/src/designer/roots.rs",
        "forge-core/src/designer/uml/diagram.rs",
        "forge-feat-db/src/designer/ide/features/dbexplorer/objects.rs",
        "forge-feat-db/src/designer/ide/features/dbmodel/file.rs",
        "forge-kit/src/debug/breakpoints.rs",
        "forge-kit/src/deploy/settings.rs",
        "forge-shell/src/designer/ide/crate_deps.rs",
        "forge-shell/src/designer/ide/features/inspect.rs",
        "forge-shell/src/designer/ide/features/stepfilter.rs",
        "ccl/src/db/conndefs.rs",
    ];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let wrong: Vec<&str> = SAVERS
        .iter()
        .copied()
        .filter(|f| {
            let text =
                std::fs::read_to_string(crates.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
            let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
            code.contains("fs::write(")
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "use ccl::fsutil::write_atomic in {wrong:#?}"
    );
}
