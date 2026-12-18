//! What a `Cargo.toml` or `craw.toml` may contain: the tables and keys the IDE knows, with a
//! one-line description each.  The manifest completion (`forge-shell`'s `crates.rs`) offers them
//! and [`crate::lint`] checks a manifest against them.

/// How often a table may appear in a manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Once,
    /// Repeated with different names (`[target.'cfg(unix)'.dependencies]`).
    Many,
    /// An array of tables (`[[bin]]`).
    Array,
}

/// A table name that can be offered: name, description, shape.
pub type TableDoc = (&'static str, &'static str, Shape);
/// A key that can be offered: name, description.
pub type KeyDoc = (&'static str, &'static str);

use Shape::{Array, Many, Once};

/// Source: the Cargo reference (manifest, workspaces, profiles, features, specifying dependencies).
pub const CARGO_TABLES: &[TableDoc] = &[
    ("package", "Package metadata.", Once),
    ("lib", "The library target.", Once),
    ("bin", "A binary target.", Array),
    ("example", "An example target.", Array),
    ("test", "An integration test target.", Array),
    ("bench", "A benchmark target.", Array),
    ("dependencies", "Dependencies of the package.", Once),
    (
        "dev-dependencies",
        "Dependencies for tests, examples and benchmarks.",
        Once,
    ),
    (
        "build-dependencies",
        "Dependencies of the build script.",
        Once,
    ),
    (
        "features",
        "Optional features and the dependencies they enable.",
        Once,
    ),
    ("workspace", "The workspace root.", Once),
    (
        "workspace.package",
        "Package fields members can inherit.",
        Once,
    ),
    (
        "workspace.dependencies",
        "Dependencies members can inherit.",
        Once,
    ),
    ("profile.dev", "Settings of the dev profile.", Once),
    ("profile.release", "Settings of the release profile.", Once),
    ("profile.test", "Settings of the test profile.", Once),
    ("profile.bench", "Settings of the bench profile.", Once),
    (
        "patch.crates-io",
        "Replaces crates.io dependencies with other sources.",
        Once,
    ),
    ("replace", "Deprecated: use [patch].", Once),
    ("lints", "Lint levels for the package.", Once),
    ("badges", "Status badges for crates.io.", Once),
    (
        "target.'cfg(...)'.dependencies",
        "Dependencies for a platform.",
        Many,
    ),
];

/// Source: what Craw reads from `craw.toml` (`entry_for`, `app_name`, `project_dependencies`).
pub const CRAW_TABLES: &[TableDoc] = &[
    ("project", "The Craw project: name and entry file.", Once),
    (
        "package",
        "Only `workspace` is read: the Cargo workspace root.",
        Once,
    ),
    ("dependencies", "Cargo dependencies of the program.", Once),
    ("dev-dependencies", "Cargo development dependencies.", Once),
    ("build-dependencies", "Cargo build dependencies.", Once),
    ("features", "Cargo features for the dependencies.", Once),
    (
        "target.'cfg(...)'.dependencies",
        "Dependencies for a platform.",
        Many,
    ),
    (
        "patch.crates-io",
        "Replaces crates.io dependencies with other sources.",
        Once,
    ),
    ("replace", "Deprecated: use [patch].", Once),
];

pub const PACKAGE_KEYS: &[KeyDoc] = &[
    ("name", "The package name."),
    ("version", "The package version (SemVer)."),
    ("edition", "The Rust edition (2015, 2018, 2021 or 2024)."),
    ("authors", "The package authors."),
    ("description", "A short description of the package."),
    ("license", "The SPDX license expression."),
    ("license-file", "Path to the license text."),
    ("repository", "URL of the source repository."),
    ("homepage", "URL of the package homepage."),
    ("documentation", "URL of the package documentation."),
    ("readme", "Path to the README file."),
    ("keywords", "Keywords for crates.io search (at most five)."),
    ("categories", "crates.io categories (at most five)."),
    ("rust-version", "The minimum supported Rust version."),
    (
        "publish",
        "Whether, and where, the package may be published.",
    ),
    ("build", "Path to the build script, or false for none."),
    ("exclude", "Files left out of the published package."),
    ("include", "Files put in the published package."),
    ("default-run", "The binary `cargo run` starts by default."),
    ("resolver", "The dependency resolver version."),
    ("workspace", "Path to the workspace root."),
    ("links", "The native library the package links to."),
    ("metadata", "Free-form data for external tools."),
    ("autobins", "Whether binaries are found in src/bin."),
    ("autoexamples", "Whether examples are found in examples/."),
    ("autotests", "Whether tests are found in tests/."),
    ("autobenches", "Whether benchmarks are found in benches/."),
];
/// What `[package]` holds in a `craw.toml`: only the workspace root is read.
pub const CRAW_PACKAGE_KEYS: &[KeyDoc] = &[PACKAGE_KEYS[20]];
/// The keys of a dependency written as a table.
pub const DEPENDENCY_KEYS: &[KeyDoc] = &[
    ("version", "The version requirement."),
    ("path", "Path to a local copy."),
    ("git", "URL of a Git repository."),
    ("branch", "The Git branch."),
    ("tag", "The Git tag."),
    ("rev", "The Git revision."),
    ("features", "Features of the dependency to enable."),
    ("optional", "Whether the dependency is optional."),
    (
        "default-features",
        "Whether the default features are enabled.",
    ),
    (
        "default_features",
        "Deprecated spelling of `default-features`.",
    ),
    ("package", "The real name of the package, when renamed."),
    ("workspace", "Inherit the dependency from the workspace."),
    ("registry", "The registry to take the package from."),
    ("registry-index", "The index URL of a registry."),
    ("artifact", "Artifact dependency kinds."),
    (
        "lib",
        "Whether an artifact dependency also links the library.",
    ),
    ("target", "The target an artifact dependency is built for."),
    (
        "public",
        "Whether the dependency is part of the public API.",
    ),
];
/// The fields of `[package]` that `[workspace.package]` can provide.
pub const WORKSPACE_PACKAGE_KEYS: &[KeyDoc] = &[
    PACKAGE_KEYS[1],
    PACKAGE_KEYS[2],
    PACKAGE_KEYS[3],
    PACKAGE_KEYS[4],
    PACKAGE_KEYS[5],
    PACKAGE_KEYS[6],
    PACKAGE_KEYS[7],
    PACKAGE_KEYS[8],
    PACKAGE_KEYS[9],
    PACKAGE_KEYS[10],
    PACKAGE_KEYS[11],
    PACKAGE_KEYS[12],
    PACKAGE_KEYS[13],
    PACKAGE_KEYS[14],
    PACKAGE_KEYS[16],
    PACKAGE_KEYS[17],
];
pub const LIB_KEYS: &[KeyDoc] = &[
    ("name", "The library name."),
    ("path", "Path to the root source file."),
    (
        "crate-type",
        "Crate types to build (lib, rlib, cdylib, ...).",
    ),
    ("test", "Whether unit tests run by default."),
    ("doctest", "Whether documentation examples are tested."),
    ("bench", "Whether benchmarks run by default."),
    ("doc", "Whether `cargo doc` documents it."),
    ("harness", "Whether to use the libtest harness."),
    ("edition", "The Rust edition of this target."),
    ("proc-macro", "Whether this is a procedural macro library."),
    ("plugin", "Deprecated compiler plugin flag."),
];
pub const TARGET_KEYS: &[KeyDoc] = &[
    ("name", "The target name."),
    ("path", "Path to the root source file."),
    ("required-features", "Features needed to build the target."),
    ("test", "Whether unit tests run by default."),
    ("bench", "Whether benchmarks run by default."),
    ("doc", "Whether `cargo doc` documents it."),
    ("harness", "Whether to use the libtest harness."),
    ("edition", "The Rust edition of this target."),
    ("doctest", "Whether documentation examples are tested."),
    (
        "crate-type",
        "Crate types to build (lib, rlib, cdylib, ...).",
    ),
    ("proc-macro", "Whether this is a procedural macro."),
];
pub const PROFILE_KEYS: &[KeyDoc] = &[
    (
        "opt-level",
        "Optimization level (0, 1, 2, 3, \"s\", \"z\").",
    ),
    ("debug", "Amount of debug information."),
    ("strip", "Strip symbols or debug info from the binary."),
    ("debug-assertions", "Enable debug assertions."),
    ("overflow-checks", "Enable integer overflow checks."),
    ("lto", "Link-time optimization (false, \"thin\", \"fat\")."),
    ("panic", "Panic strategy (\"unwind\" or \"abort\")."),
    ("incremental", "Enable incremental compilation."),
    ("codegen-units", "Number of parallel code generation units."),
    ("rpath", "Set the rpath of the binary."),
    ("inherits", "The profile this one starts from."),
    ("split-debuginfo", "Where debug info is stored."),
    ("codegen-backend", "The code generator to use (unstable)."),
    (
        "trim-paths",
        "Remove path prefixes from the binary (unstable).",
    ),
    ("rustflags", "Extra compiler flags (unstable)."),
];
pub const WORKSPACE_KEYS: &[KeyDoc] = &[
    ("members", "Paths of the member packages."),
    ("exclude", "Paths excluded from the workspace."),
    ("resolver", "The dependency resolver version."),
    (
        "default-members",
        "Members used when no package is selected.",
    ),
    ("package", "Package fields members can inherit."),
    ("dependencies", "Dependencies members can inherit."),
    ("metadata", "Free-form data for external tools."),
    ("lints", "Lint levels members can inherit."),
];
pub const PROJECT_KEYS: &[KeyDoc] = &[
    ("name", "The program name."),
    ("entry", "The entry file of the program."),
];

/// The tables offered in a manifest of the given kind.
pub fn tables_of(craw: bool) -> &'static [TableDoc] {
    if craw { CRAW_TABLES } else { CARGO_TABLES }
}

/// The keys offered in `table` of a manifest of the given kind.
pub fn keys_of(craw: bool, table: &str) -> &'static [KeyDoc] {
    match (craw, table) {
        (true, "project") => PROJECT_KEYS,
        (true, "package") => CRAW_PACKAGE_KEYS,
        (true, _) => &[],
        (false, "package") => PACKAGE_KEYS,
        (false, "workspace.package") => WORKSPACE_PACKAGE_KEYS,
        (false, "lib") => LIB_KEYS,
        (false, "bin" | "example" | "test" | "bench") => TARGET_KEYS,
        (false, "workspace") => WORKSPACE_KEYS,
        (false, t) if matches!(t.strip_prefix("profile."), Some(n) if !n.contains('.')) => {
            PROFILE_KEYS
        }
        _ => &[],
    }
}
