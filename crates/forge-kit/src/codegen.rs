//! The code side of a designed form, and project code generation (the external editor and the build messages are here too).
//!
//! Project code generation.  The helpers every language uses live here (package and unit names, where CCL is, copying a project, the
//! CCL features a form needs); the generation of one language's units and manifests is that language's, offered through
//! [`CodegenProvider`] (the Rust one registers itself): the functions below that forward keep the names they always had.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::project::Unit;
use crate::lang::UnitHandler;
pub use crate::lang::diagnostics::{BuildMessage, parse_build_output, same_file};

/// The module name of a form unit: `Unit1.rfm` → `unit1`.
pub fn unit_module(rfm: &Path) -> String {
    let stem = rfm
        .file_stem()
        .map_or_else(|| "unit1".into(), |s| s.to_string_lossy().to_string());
    let mut m: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if m.is_empty() || m.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        m.insert(0, 'u');
    }
    m
}

/// A Cargo package name from a folder name.
pub fn package_name(dir: &Path) -> String {
    let n: String = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    // KIT-24: runs of separators become one (a doubled one is not a valid Nim identifier).
    let mut collapsed = String::with_capacity(n.len());
    for c in n.chars() {
        if c != '-' || !collapsed.ends_with('-') {
            collapsed.push(c);
        }
    }
    let n = collapsed.trim_matches('-').to_string();
    if n.is_empty() {
        return "app".to_string();
    }
    // Names cargo refuses (keywords, the standard crates) and Python cannot import (keywords).
    const RESERVED: &[&str] = &[
        "abstract",
        "alloc",
        "and",
        "as",
        "assert",
        "async",
        "await",
        "become",
        "box",
        "break",
        "class",
        "const",
        "continue",
        "core",
        "crate",
        "def",
        "del",
        "do",
        "dyn",
        "elif",
        "else",
        "enum",
        "except",
        "extern",
        "false",
        "final",
        "finally",
        "fn",
        "for",
        "from",
        "gen",
        "global",
        "if",
        "impl",
        "import",
        "in",
        "is",
        "lambda",
        "let",
        "loop",
        "macro",
        "match",
        "mod",
        "move",
        "mut",
        "nonlocal",
        "not",
        "or",
        "override",
        "pass",
        "priv",
        "proc-macro",
        "pub",
        "raise",
        "ref",
        "return",
        "self",
        "static",
        "std",
        "struct",
        "super",
        "test",
        "trait",
        "true",
        "try",
        "type",
        "typeof",
        "unsafe",
        "unsized",
        "use",
        "virtual",
        "where",
        "while",
        "with",
        "yield",
    ];
    if n.chars().next().is_some_and(|c| c.is_ascii_digit()) || RESERVED.contains(&n.as_str()) {
        format!("app-{n}")
    } else {
        n
    }
}

/// Copies the project in `from` (not what cargo built) to `to`, renamed
/// after `to` as [`package_name`] names it: the crate's name, its Rust
/// identifier (`my_app`) where code, headers or `[lib]` use one, and the
/// files named after it.  Returns each file's old and new path.
pub fn copy_project(from: &Path, to: &Path) -> std::io::Result<Vec<(PathBuf, PathBuf)>> {
    let (old, new) = (package_name(from), package_name(to));
    let (old_id, new_id) = (old.replace('-', "_"), new.replace('-', "_"));
    // What a build made: cargo's, zig's and nim's (a nimble package's bin/).
    let nimble = crate::lang::by_id("nim").is_some_and(|l| l.is_project(from));
    let built = |name: &std::ffi::OsStr| {
        name == "target"
            || name == "Cargo.lock"
            || name == "zig-out"
            || name == ".zig-cache"
            || name == "nimcache"
            || (nimble && name == "bin")
    };
    // KIT-25: copying a folder into itself would walk its own output.
    if to.starts_with(from) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the destination is inside the project",
        ));
    }
    if from.starts_with(to) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the project is inside the destination",
        ));
    }
    let mut moved = Vec::new();
    let mut stack = vec![from.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            if d == from && built(&e.file_name()) {
                continue;
            }
            let p = e.path();
            // A link (the Zig project's way to the runtime, in .rust-studio) is not part of the project.
            if e.file_type()?.is_symlink() {
                continue;
            }
            if e.file_type()?.is_dir() {
                // KIT-25: version-control metadata and dependency caches are not part of the copy.
                let name = e.file_name();
                if [
                    ".git",
                    ".hg",
                    ".svn",
                    "node_modules",
                    ".venv",
                    "__pycache__",
                ]
                .iter()
                .any(|n| name == *n)
                {
                    continue;
                }
                stack.push(p);
                continue;
            }
            let rel = p.strip_prefix(from).unwrap_or(&p).to_path_buf();
            // The crate's name as written (a package's `.rpk`, the README,
            // pyproject.toml), else as a Rust identifier.
            let by_name = matches!(p.extension().and_then(|x| x.to_str()), Some("rpk" | "md"))
                || rel == Path::new("pyproject.toml");
            let swap = |s: &str| {
                if by_name {
                    replace_word(s, &old, &new)
                } else {
                    replace_word(s, &old_id, &new_id)
                }
            };
            let target = to.join(
                rel.components()
                    .map(|c| swap(&c.as_os_str().to_string_lossy()))
                    .collect::<PathBuf>(),
            );
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match std::fs::read_to_string(&p) {
                Ok(text) if rel == Path::new("Cargo.toml") => {
                    // `[package] name` is the crate's name; `[lib] name` an
                    // identifier.
                    let mut package = false;
                    let lines: Vec<String> = text
                        .split_inclusive('\n')
                        .map(|l| {
                            if l.trim_start().starts_with('[') {
                                package = l.trim().starts_with("[package]");
                            }
                            if package {
                                replace_word(l, &old, &new)
                            } else {
                                replace_word(l, &old_id, &new_id)
                            }
                        })
                        .collect();
                    std::fs::write(&target, lines.concat())?;
                }
                Ok(text) => std::fs::write(&target, swap(&text))?,
                // Not text: copied as it is.
                Err(_) => {
                    std::fs::copy(&p, &target)?;
                }
            }
            moved.push((p, target));
        }
    }
    // What a language keeps in its manifest that goes with the (new) name (a Zig package's fingerprint).
    for l in crate::lang::all() {
        l.after_project_rename(to)?;
    }
    Ok(moved)
}

/// The environment variable that says where CCL is: the folder with
/// CCL's `crates/`.  Projects take CCL from there, so a project builds
/// wherever CCL is installed; Final Forge sets it for the programs it
/// starts (cargo, rust-analyzer, the terminals) when it is not set.
pub const CCL_PATH_VAR: &str = "CCL_PATH";

/// Whether `dir` is a CCL source folder (`crates/ccl/Cargo.toml` is package `ccl`).
pub fn is_ccl_dir(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("crates").join("ccl").join("Cargo.toml"))
        .ok()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok())
        .is_some_and(|d| {
            d.get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                == Some("ccl")
        })
}

/// `CCL_PATH`, when it names a CCL folder.
pub fn ccl_path_from_env() -> Option<String> {
    let p = std::env::var(CCL_PATH_VAR).ok()?;
    let p = p.trim().trim_matches('"');
    (!p.is_empty() && is_ccl_dir(Path::new(p))).then(|| p.to_string())
}

/// The CCL an installed Final Forge carries: the `ccl` folder beside its
/// executable, when it holds CCL's `Cargo.toml` (the installer puts it
/// there: the sources every project builds against, and the samples).
pub fn bundled_ccl_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundled_ccl_dir_in(exe.parent()?)
}

/// [`bundled_ccl_dir`] for an executable in `exe_dir`.
pub fn bundled_ccl_dir_in(exe_dir: &Path) -> Option<PathBuf> {
    crate::sysdeps::bundle_dirs(exe_dir)
        .into_iter()
        .map(|d| d.join("ccl"))
        .find(|d| is_ccl_dir(d))
}

/// The CCL of this Final Forge: the one bundled beside the executable
/// when installed, else the CCL it was built from (a development build
/// runs from `target`, where there is no bundle).
pub fn install_root() -> String {
    install_root_in(
        std::env::current_exe()
            .ok()
            .as_deref()
            .and_then(Path::parent),
    )
}

/// [`install_root`] for an executable in `exe_dir`: the bundled CCL, else the folder this IDE was
/// compiled in when it is a CCL folder here, else a CCL checkout above `exe_dir` (a build copied
/// out of another machine's tree, such as `dist/<server>/windows-release` in the repository).
pub fn install_root_in(exe_dir: Option<&Path>) -> String {
    install_root_with(exe_dir, ccl::SOURCE_DIR)
}

/// [`install_root_in`] with the compile-time source folder named.
pub fn install_root_with(exe_dir: Option<&Path>, source_dir: &str) -> String {
    exe_dir
        .and_then(bundled_ccl_dir_in)
        .or_else(|| is_ccl_dir(Path::new(source_dir)).then(|| PathBuf::from(source_dir)))
        .or_else(|| exe_dir.and_then(checkout_ccl_dir_above))
        .map_or_else(
            || source_dir.to_string(),
            |d| d.to_string_lossy().into_owned(),
        )
}

/// The nearest folder at or above `dir` (a few levels) that is a CCL checkout.
pub fn checkout_ccl_dir_above(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .take(6)
        .find(|d| is_ccl_dir(d))
        .map(Path::to_path_buf)
}

/// REL-22: a new project starts from the lock file of the CCL bundled with this Final Forge, so its dependencies are
/// the versions that installation was tested with (cargo drops the entries the project does not need) rather than
/// whatever crates.io serves on the day of the first build.  Does nothing when the project has a lock file, when CCL
/// is not the bundled one (`CCL_PATH` elsewhere, or a development build) or the bundle has none.  Returns whether it
/// copied.
pub fn seed_cargo_lock(dir: &Path) -> bool {
    let Some(bundle) = bundled_ccl_dir() else {
        return false;
    };
    if !same_ccl_path(&ccl_path(), &bundle.to_string_lossy()) {
        return false;
    }
    seed_cargo_lock_from(dir, &bundle)
}

/// [`seed_cargo_lock`] with the CCL folder `ccl` named.
pub fn seed_cargo_lock_from(dir: &Path, ccl: &Path) -> bool {
    let (from, to) = (ccl.join("Cargo.lock"), dir.join("Cargo.lock"));
    from.is_file() && !to.exists() && std::fs::copy(from, to).is_ok()
}

/// Whether no CCL source can be found (REL-13): none bundled beside the executable in `exe_dir`, and `source_dir` (the
/// folder this IDE was compiled in) is not a CCL folder either.  Projects cannot be built then.
pub fn ccl_missing_in(exe_dir: Option<&Path>, source_dir: &str) -> bool {
    !is_ccl_dir(Path::new(&install_root_with(exe_dir, source_dir)))
}

/// [`ccl_missing_in`] for this executable and `ccl::SOURCE_DIR`.
pub fn ccl_missing() -> bool {
    ccl_missing_in(
        std::env::current_exe()
            .ok()
            .as_deref()
            .and_then(Path::parent),
        ccl::SOURCE_DIR,
    )
}

/// Where the `ccl` crate is inside the CCL folder.
pub const CCL_CRATE_DIR: &str = "/crates/ccl";

/// The `ccl` crate of the CCL folder `ccl` (what a project's `ccl = { path = ... }` names).
pub fn ccl_crate_dir(ccl: &str) -> String {
    format!("{}{CCL_CRATE_DIR}", ccl.trim_end_matches(['/', '\\']))
}

/// Where CCL is, for the projects' path dependency: `CCL_PATH`, else the
/// CCL of this Final Forge ([`install_root`]).
pub fn ccl_path() -> String {
    norm_path(&ccl_path_from_env().unwrap_or_else(install_root))
}

/// Gives this process `CCL_PATH` (this Final Forge's CCL) when it has none
/// that names a CCL folder, so the builds, terminals and tools it starts
/// find CCL as a command line with `CCL_PATH` set does.  Called at
/// start-up, before any other thread.
pub fn export_ccl_path() {
    if ccl_path_from_env().is_none() {
        // SAFETY: start-up, single-threaded: nothing reads the environment meanwhile.
        unsafe { std::env::set_var(CCL_PATH_VAR, norm_path(&install_root())) };
    } else {
        CCL_PATH_INHERITED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether `a` and `b` name the same folder (slashes and case aside on Windows).
pub fn same_ccl_path(a: &str, b: &str) -> bool {
    under_root(&norm_path(a), &norm_path(b)) == Some("")
}

/// `CCL_PATH` as saved for every new process: on Windows the user's or
/// the system's environment (the registry); elsewhere the value Final
/// Forge was started with.
pub fn saved_ccl_path() -> Option<String> {
    #[cfg(windows)]
    {
        crate::sysenv::saved_var(CCL_PATH_VAR)
    }
    #[cfg(not(windows))]
    {
        CCL_PATH_INHERITED
            .load(std::sync::atomic::Ordering::Relaxed)
            .then(|| std::env::var(CCL_PATH_VAR).ok())
            .flatten()
    }
}

/// Saves `CCL_PATH` = `path` for the user's account (Windows: `setx`, so
/// new command prompts have it; this process has it already).
pub fn save_ccl_path(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("setx");
        cmd.args([CCL_PATH_VAR, &path.replace('/', "\\")]);
        crate::workflow::hide_console(&mut cmd);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("add `export CCL_PATH=...` to your shell profile".into())
    }
}

/// `manifest` with its CCL at `ccl` (the CCL folder: [`ccl_path`]): when the
/// `ccl` dependency has an absolute path to another folder (the project was
/// made on another machine, or before CCL moved), that path, and every other
/// dependency path inside the old CCL folder (`packages/python`, ...), moves
/// to `ccl`; the dependency itself names the crate, `<ccl>/crates/ccl`
/// ([`ccl_crate_dir`]).  A relative path is the project's own choice and stays.  `None`
/// when nothing changes.
pub fn with_ccl_path(manifest: &str, ccl: &str) -> Option<String> {
    with_ccl_path_checked(manifest, ccl, true).map(|(text, _)| text)
}

/// Whether the user chose this Final Forge's CCL explicitly (`CCL_PATH` set for the process
/// or saved): only then is a project's valid CCL checkout elsewhere repointed.
pub fn ccl_path_is_explicit() -> bool {
    CCL_PATH_INHERITED.load(std::sync::atomic::Ordering::Relaxed) || saved_ccl_path().is_some()
}

/// Strips a leading byte order mark and parses the manifest (KIT-02).
pub fn parse_manifest(text: &str) -> Option<toml_edit::DocumentMut> {
    text.strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .parse::<toml_edit::DocumentMut>()
        .ok()
}

/// The text of `doc` in the line ends and byte order mark of `original` (KIT-02).
pub fn toml_roundtrip(original: &str, doc: &toml_edit::DocumentMut) -> String {
    let mut text = doc.to_string();
    if original.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if original.starts_with('\u{FEFF}') {
        text.insert(0, '\u{FEFF}');
    }
    text
}

/// [`with_ccl_path`] and the old CCL folder it replaced.  With `force == false` a project
/// whose CCL path names an existing CCL checkout is left alone (KIT-01).
pub fn with_ccl_path_checked(manifest: &str, ccl: &str, force: bool) -> Option<(String, String)> {
    let mut doc = parse_manifest(manifest)?;
    let old = doc
        .get("dependencies")?
        .get("ccl")?
        .get("path")?
        .as_str()?
        .to_string();
    let (old, ccl) = (norm_path(&old), norm_path(ccl));
    // The dependency names the crate; a path from before the crates/ layout names the folder itself.
    let old_root = old.strip_suffix(CCL_CRATE_DIR).unwrap_or(&old).to_string();
    if !is_absolute_path(&old) || (old_root != old && under_root(&old_root, &ccl) == Some("")) {
        return None;
    }
    if !force && is_ccl_dir(Path::new(&old_root)) {
        return None;
    }
    let old = old_root;
    let old_root_text = old.clone();
    fn fix(deps: &mut toml_edit::Item, old: &str, ccl: &str) {
        let Some(t) = deps.as_table_like_mut() else {
            return;
        };
        for (_, v) in t.iter_mut() {
            let Some(item) = v.as_table_like_mut().and_then(|d| d.get_mut("path")) else {
                continue;
            };
            let Some(p) = item.as_str().map(norm_path) else {
                continue;
            };
            let Some(rest) = under_root(&p, old) else {
                continue;
            };
            let new = if rest.is_empty() {
                format!("{ccl}{CCL_CRATE_DIR}")
            } else {
                format!("{ccl}{rest}")
            };
            if let Some(v) = item.as_value_mut() {
                let decor = v.decor().clone();
                *v = toml_edit::Value::from(new);
                *v.decor_mut() = decor;
            }
        }
    }
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    for kind in KINDS {
        if let Some(d) = doc.get_mut(kind) {
            fix(d, &old, &ccl);
        }
    }
    if let Some(targets) = doc.get_mut("target").and_then(|t| t.as_table_like_mut()) {
        for (_, t) in targets.iter_mut() {
            for kind in KINDS {
                if let Some(d) = t.get_mut(kind) {
                    fix(d, &old, &ccl);
                }
            }
        }
    }
    if let Some(patches) = doc.get_mut("patch").and_then(|t| t.as_table_like_mut()) {
        for (_, p) in patches.iter_mut() {
            fix(p, &old, &ccl);
        }
    }
    let text = toml_roundtrip(manifest, &doc);
    (text != manifest).then_some((text, old_root_text))
}

/// Brings the CCL paths of the project in `dir` to [`ccl_path`] (see
/// [`with_ccl_path`]): the old and the new CCL folder when its `Cargo.toml` changed.
/// `force` is true when the user asked for it (the command line); otherwise a project's
/// existing CCL checkout is left alone unless the user chose this CCL (`CCL_PATH`).
pub fn sync_ccl_path(dir: &Path, force: bool) -> std::io::Result<Option<(String, String)>> {
    let manifest = dir.join("Cargo.toml");
    let Ok(bytes) = std::fs::read(&manifest) else {
        return Ok(None);
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let new_root = ccl_path();
    match with_ccl_path_checked(&text, &new_root, force || ccl_path_is_explicit()) {
        Some((new, old)) => {
            crate::textfile::write_atomic(&manifest, new.as_bytes())?;
            Ok(Some((old, new_root)))
        }
        None => Ok(None),
    }
}

/// The CCL features a form needs: `code-editor-core` and the grammars of
/// its `CodeEdit`s' languages ([`code_edit_features`]), the storage of each
/// dataset class (`db-sqlite`, ...), `db` for the data controls alone.
pub fn features_for_form(rfm_text: &str) -> Vec<&'static str> {
    let classes: Vec<String> = rfm_text
        .lines()
        .filter_map(|l| {
            l.trim_start()
                .split_once(':')
                .filter(|(head, _)| {
                    ["object", "inherited", "inline"]
                        .iter()
                        .any(|k| head.trim_start().starts_with(k))
                })
                .map(|(_, c)| ccl::component::modern_class_name(c.trim()).to_ascii_lowercase())
        })
        .collect();
    let has = |prefixes: &[&str]| {
        classes
            .iter()
            .any(|c| prefixes.iter().any(|p| c.starts_with(p)))
    };
    let storages = [
        (&["sqlite"][..], "db-sqlite"),
        (&["csvdataset"][..], "db-csv"),
        (&["parquetdataset"][..], "db-parquet"),
        (&["postgresql"][..], "db-postgres"),
        (&["mysql"][..], "db-mysql"),
        (&["odbc"][..], "db-odbc"),
        (&["batchmove"][..], "db-batchmove"),
        (&["localsql"][..], "db-localsql"),
        (&["storedproc"][..], "db-storedproc"),
        (&["metainfoquery"][..], "db-metainfo"),
        (&["eventalerter"][..], "db-events"),
        (&["updatesql"][..], "db-updatesql"),
        (&["tracefile"][..], "db-trace"),
    ];
    let mut out: Vec<&'static str> = Vec::new();
    if has(&["codeedit"]) {
        out.push("code-editor-core");
        out.extend(code_edit_features(rfm_text));
    }
    if has(&["webview"]) {
        out.push("webview");
    }
    out.extend(storages.iter().filter(|(p, _)| has(p)).map(|(_, f)| *f));
    // A query's macros or escape sequences (FireDAC's preprocessing).
    if has(&["sqlitequery", "postgresqlquery", "mysqlquery", "odbcquery"])
        && (rfm_text.contains("Macros = <")
            || ["{fn ", "{d '", "{t '", "{ts '", "{id ", "{IF ", "{if "]
                .iter()
                .any(|e| rfm_text.contains(e)))
    {
        out.push("db-macros");
    }
    // A connection's recovery (`AutoReconnect`, `OnLost`, ...) and login
    // prompt (`LoginPrompt`, `OnLogin`).
    let connection = has(&[
        "sqliteconnection",
        "postgresqlconnection",
        "mysqlconnection",
        "odbcconnection",
    ]);
    let prop = |names: &[&str]| {
        rfm_text.lines().any(|l| {
            names
                .iter()
                .any(|n| l.trim_start().starts_with(&format!("{n} =")))
        })
    };
    if connection && prop(&["AutoReconnect", "OnLost", "OnRecover", "OnRestored"]) {
        out.push("db-reconnect");
    }
    if connection
        && (rfm_text.lines().any(|l| l.trim() == "LoginPrompt = True") || prop(&["OnLogin"]))
    {
        out.push("db-login");
    }
    // Commands on a worker: a connection's `CmdExecMode` (a streamed one
    // is not `amBlocking`) and its `AfterExecute` / `OnExecuteError`.
    if connection && prop(&["CmdExecMode", "AfterExecute", "OnExecuteError"]) {
        out.push("db-async");
    }
    // A pooled connection (`Pooled`, `PoolMaximumItems`, ...).  A
    // definition file's `Pooled = True` is not in the form: the project
    // turns `db-pool` on itself then.
    if connection
        && prop(&[
            "Pooled",
            "PoolMaximumItems",
            "PoolCleanupTimeout",
            "PoolExpireTimeout",
            "PoolWaitTimeout",
        ])
    {
        out.push("db-pool");
    }
    // A dataset's `FetchOptions` (records read as needed).
    if rfm_text
        .lines()
        .any(|l| l.trim_start().starts_with("FetchOptions."))
    {
        out.push("db-fetch");
    }
    // Exact decimals and typed dates, GUIDs and time zones: a persistent
    // field declared as one of the types that only they have.  (`ftDate`,
    // `ftCurrency`... existed before as text and floats: a form that names
    // them keeps that, unless the project turns the features on.)
    let data_type = |names: &[&str]| {
        rfm_text.lines().any(|l| {
            l.trim()
                .strip_prefix("DataType = ")
                .is_some_and(|t| names.contains(&t.trim()))
        })
    };
    if data_type(&["ftBCD", "ftFMTBcd"]) {
        out.push("db-decimal");
    }
    if data_type(&["ftGuid", "ftTimeStampOffset"]) {
        out.push("db-datetime");
    }
    if out.iter().all(|f| !f.starts_with("db"))
        && has(&[
            "datasource",
            "dbgrid",
            "dbnavigator",
            "dblookup",
            "dbradiogroup",
            "memdataset",
            "sqltransaction",
            "sqlscript",
            "datasetexporter",
        ])
    {
        out.push("db");
    }
    // The optional components, a feature each (by exact class name).
    for c in &classes {
        if let Some((_, f)) = CLASS_FEATURES
            .iter()
            .find(|(class, _)| class.eq_ignore_ascii_case(c))
        {
            out.push(f);
        } else if is_standard_action(c) {
            out.push("std-actions");
        }
    }
    if has_svg_picture(rfm_text) {
        out.push("image-svg");
    }
    // Animated pictures (and WebP) decode with CCL's codecs.
    out.extend(animation_decoders(rfm_text));
    // A list of objects as a dataset needs the data components too, and a
    // property grid shows the properties' categories and descriptions.
    if has(&["objectdataset"]) {
        out.push("db");
    }
    if has(&["propertygrid"]) {
        out.push("prop-meta");
    }
    // A grid's cell text events and column styles (image, link, progress).
    if sets_property(rfm_text, "OnGetCellText")
        || sets_property(rfm_text, "OnSetCellText")
        || rfm_text.lines().any(|l| {
            matches!(
                l.trim().strip_prefix("Style = "),
                Some("csImage" | "csLink" | "csProgress")
            )
        })
    {
        out.push("grid-extras");
    }
    // Bundled icons (`IconName`, an image list's `Icons`).
    if !icons_for_form(rfm_text).is_empty() {
        out.push("icons");
    }
    // The extension properties every control has once installed.
    out.extend(
        PROPERTY_FEATURES
            .iter()
            .filter(|(p, _)| sets_property(rfm_text, p))
            .map(|(_, f)| *f),
    );
    let mut seen = std::collections::HashSet::new();
    out.retain(|f| seen.insert(*f));
    out
}

/// The grammar features (`code-editor-rust`, ...) of the `CodeEdit`s in a
/// form: the one each `Language` names, and Rust for a `CodeEdit` without
/// one (plain text in the form; its language is then usually set in code).
/// Plain text and `.rfm` need no grammar.
pub fn code_edit_features(rfm_text: &str) -> Vec<&'static str> {
    use ccl::types::EnumValue;
    let mut out: Vec<&'static str> = Vec::new();
    // Each open `object` (or collection `item`) block: whether it is a
    // `CodeEdit`, and whether it set `Language`.
    let mut blocks: Vec<(bool, bool)> = Vec::new();
    for line in rfm_text.lines() {
        let t = line.trim();
        if let Some((_, class)) = t.split_once(':').filter(|(head, _)| {
            ["object", "inherited", "inline"]
                .iter()
                .any(|k| head.starts_with(k))
        }) {
            blocks.push((
                ccl::component::modern_class_name(class.trim())
                    .to_ascii_lowercase()
                    .starts_with("codeedit"),
                false,
            ));
        } else if t.eq_ignore_ascii_case("item") {
            blocks.push((false, false));
        } else if t.eq_ignore_ascii_case("end") || t.eq_ignore_ascii_case("end>") {
            if let Some((true, false)) = blocks.pop() {
                out.push("code-editor-rust");
            }
        } else if let Some((name, value)) = t.split_once('=')
            && name.trim().eq_ignore_ascii_case("Language")
            && let Some(top) = blocks.last_mut().filter(|b| b.0)
        {
            top.1 = true;
            let value = value.trim();
            match ccl::extra::CodeLanguage::ALL
                .iter()
                .find(|l| l.ident().eq_ignore_ascii_case(value))
            {
                Some(l) => out.extend(l.cargo_feature()),
                // A language this CCL does not know: the default.
                None => out.push("code-editor-rust"),
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|f| seen.insert(*f));
    out
}

/// The CCL feature each optional component class needs (`ext-edits`,
/// `ext-lists`, `ext-containers`, `ext-indicators`, the application events,
/// the dialogs and services).
pub const CLASS_FEATURES: &[(&str, &str)] = &[
    // Edits.
    ("MdButton", "material"),
    ("MdFab", "material"),
    ("MdSwitch", "material"),
    ("MdCheck", "material"),
    ("MdRadio", "material"),
    ("MdSlider", "material"),
    ("MdProgress", "material"),
    ("MdTextField", "material"),
    ("MdCard", "material"),
    ("MdListTile", "material"),
    ("MdAppBar", "material"),
    ("MdNavBar", "material"),
    ("MdSegmented", "material"),
    ("MdText", "material"),
    ("MdDivider", "material"),
    ("NumberBox", "numberbox"),
    ("ValidateEdit", "numberbox"),
    ("SearchBox", "searchbox"),
    ("DateEdit", "dateedit"),
    ("TimeEdit", "dateedit"),
    ("CalendarDialog", "dateedit"),
    ("CalcEdit", "calcedit"),
    ("CalculatorDialog", "calcedit"),
    ("HotKey", "hotkey"),
    // Lists.
    ("ComboBoxEx", "comboex"),
    ("ImageListBox", "comboex"),
    ("CheckComboBox", "comboex"),
    ("ListFilterEdit", "filteredit"),
    ("ListViewFilterEdit", "filteredit"),
    ("TreeFilterEdit", "filteredit"),
    // Containers and navigation.
    ("CardPanel", "cardpanel"),
    ("Card", "cardpanel"),
    ("Notebook", "cardpanel"),
    ("Page", "cardpanel"),
    ("PageList", "pagelist"),
    ("PageListTreeView", "pagelist"),
    ("CategoryPanelGroup", "categorypanel"),
    ("CategoryPanel", "categorypanel"),
    ("RollOut", "categorypanel"),
    ("TabBar", "tabbar"),
    ("TabSet", "tabbar"),
    ("NavigationPane", "navpane"),
    ("NavPanePage", "navpane"),
    ("ButtonPanel", "buttonpanel"),
    ("Wizard", "wizard"),
    ("WizardPage", "wizard"),
    ("SplitView", "splitview"),
    ("CaptionPanel", "captionpanel"),
    ("DividerBevel", "captionpanel"),
    ("GroupHeader", "captionpanel"),
    ("ButtonGroup", "buttongroup"),
    ("CategoryButtons", "buttongroup"),
    ("PairSplitter", "pairsplitter"),
    ("PairSplitterSide", "pairsplitter"),
    ("StackPanel", "pairsplitter"),
    ("EmbeddedFormPanel", "embeddedform"),
    ("ControlList", "controllist"),
    // Buttons, labels, indicators, notifications.
    ("ToggleSwitch", "toggleswitch"),
    ("ActivityIndicator", "activityindicator"),
    ("ColorButton", "colorbutton"),
    ("MarkupLabel", "markuplabel"),
    ("LinkLabel", "markuplabel"),
    ("BalloonHint", "notifications"),
    ("DesktopAlert", "notifications"),
    ("PopupNotifier", "notifications"),
    // The application's events.
    ("ApplicationEvents", "app-events"),
    ("ApplicationProperties", "app-events"),
    ("ClipboardMonitor", "app-events"),
    // Dialogs and services.
    ("ProgressDialog", "ext-dialogs"),
    ("DSADialog", "ext-dialogs"),
    ("LoginDialog", "ext-dialogs"),
    ("DualListDialog", "ext-dialogs"),
    ("MRUManager", "app-services"),
    ("AppInstances", "app-services"),
    ("IdleTimer", "app-services"),
    ("SearchFiles", "app-services"),
    ("StrHolder", "app-services"),
    ("MultiStringHolder", "app-services"),
    ("IniFileStorage", "file-storage"),
    ("XMLStorage", "file-storage"),
    ("JSONStorage", "file-storage"),
    ("PrintPreview", "print-preview"),
    ("Process", "process"),
    ("ChangeNotify", "fswatch"),
    // .NET gap packages: validation, binding, the property grid.
    ("ValidationSummaryList", "validation"),
    ("BindingSource", "binding"),
    ("Binding", "binding"),
    ("ListBinding", "binding"),
    ("ObjectDataSet", "binding"),
    ("PropertyGrid", "property-grid"),
    // .NET gap packages: commands and undo, notifications, settings, the
    // application's lifecycle, the log view, the small controls.
    ("CommandAction", "commands"),
    ("UndoStack", "undo"),
    ("Toast", "native-notifications"),
    ("AppSettings", "settings"),
    ("AppLifecycle", "app-lifecycle"),
    ("LogView", "log-view"),
    ("Viewbox", "viewbox"),
    ("UniformGrid", "uniform-grid"),
    ("DomainUpDown", "domainupdown"),
    ("Animator", "animation"),
    ("HelpProvider", "help-provider"),
    // N10: printing.
    ("PrintDocument", "print-document"),
    // W3: the modern (web-style) controls and the media controls.
    ("Chip", "chip"),
    ("ChipGroup", "chip"),
    ("Badge", "badge"),
    ("Avatar", "avatar"),
    ("AvatarGroup", "avatar"),
    ("Rating", "rating"),
    ("Stepper", "stepper"),
    ("Breadcrumb", "breadcrumb"),
    ("Skeleton", "skeleton"),
    ("SkeletonPanel", "skeleton"),
    ("EmptyState", "empty-state"),
    ("CommandPalette", "command-palette"),
    ("LottieView", "lottie"),
    ("RichView", "richtext"),
    ("MarkdownView", "code-editor-core"),
    ("MediaPlayer", "media-player"),
    // W4: the dashboard components.
    ("Sparkline", "sparkline"),
    ("RadialGauge", "gauge"),
    ("LinearGauge", "gauge"),
    ("KpiCard", "kpi-card"),
    ("HeatMap", "heatmap"),
    ("Gantt", "gantt"),
    ("FlameGraph", "flame-graph"),
    // GraphView: node and edge diagrams.
    ("GraphView", "graph-view"),
    // The docking host and its overlay panels.
    ("DockHost", "dock-host"),
    ("OverlayPanel", "dock-host"),
];

/// The bundled icons a form names (`IconName = 'save'`, the `Icons` of
/// an image list), as the set calls them (old names resolved), sorted.
/// Unknown names are left out.
pub fn icons_for_form(rfm_text: &str) -> Vec<&'static str> {
    ccl::icons::register_all();
    let unquote = |v: &str| -> Option<String> {
        let v = v.trim();
        let inner = v.strip_prefix('\'')?.strip_suffix('\'')?;
        Some(inner.replace("''", "'"))
    };
    let mut specs: Vec<String> = Vec::new();
    let mut in_icons = false;
    for line in rfm_text.lines() {
        let t = line.trim();
        if in_icons {
            let item = t.trim_end_matches(')');
            if let Some(s) = unquote(item) {
                specs.push(s);
            }
            if t.ends_with(')') {
                in_icons = false;
            }
            continue;
        }
        if let Some((name, value)) = t.split_once('=') {
            let name = name.trim();
            if name.eq_ignore_ascii_case("IconName")
                || name.to_ascii_lowercase().ends_with(".iconname")
            {
                specs.extend(unquote(value));
            } else if name.eq_ignore_ascii_case("Icons.Strings") && value.trim().starts_with('(') {
                let rest = value.trim()[1..].trim();
                if rest.is_empty() {
                    in_icons = true;
                } else {
                    for part in rest
                        .trim_end_matches(')')
                        .split('\'')
                        .collect::<Vec<_>>()
                        .chunks(2)
                    {
                        if let [_, v] = part {
                            specs.push(v.to_string());
                        }
                    }
                }
            }
        }
    }
    let mut out: Vec<&'static str> = specs
        .iter()
        .filter_map(|s| ccl::icons::Icon::parse(s))
        .filter_map(|i| i.data())
        .map(|d| d.name())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The Rust name of an icon's static (`folder-open` -> `FOLDER_OPEN`).
pub fn icon_static_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("I_{s}")
    } else {
        s
    }
}

/// The line of `main.rs` that registers the icons the forms name:
/// `ccl::icons::use_icons(&[&ccl::icons::lucide::SAVE, ...]);` (a program
/// links only these).
pub fn icon_registration_line(names: &[&str]) -> String {
    let list: Vec<String> = names
        .iter()
        .map(|n| format!("&ccl::icons::lucide::{}", icon_static_name(n)))
        .collect();
    format!("ccl::icons::use_icons(&[{}]);", list.join(", "))
}

/// The icons every form of the project in `dir` names (and `rfm`'s).
pub fn project_icons(dir: &Path, rfm: &Path) -> Vec<&'static str> {
    let mut forms: Vec<PathBuf> = std::fs::read_dir(dir.join("src"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rfm") || e.eq_ignore_ascii_case("lfm"))
        })
        .collect();
    if !forms.iter().any(|f| same_file(f, rfm)) {
        forms.push(rfm.to_path_buf());
    }
    let mut out: Vec<&'static str> = forms
        .iter()
        .flat_map(|f| icons_for_form(&std::fs::read_to_string(f).unwrap_or_default()))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The CCL feature that installs a property every control (or a
/// validation component) gets: setting it in a form needs the feature.
pub const PROPERTY_FEATURES: &[(&str, &str)] = &[
    ("CausesValidation", "validation"),
    ("OnValidating", "validation"),
    ("OnValidated", "validation"),
    ("AutoValidate", "validation"),
    ("ShowValidationErrors", "validation"),
    ("ValidationRules", "validation"),
    ("AccessibleName", "accessibility"),
    ("AccessibleDescription", "accessibility"),
    ("AccessibleRole", "accessibility"),
    // N9: right to left.
    ("BiDiMode", "i18n"),
    ("ParentBiDiMode", "i18n"),
    // W2-S: per-control styles.
    ("StyleName", "per-control-styles"),
    ("StyleElements", "per-control-styles"),
    // Page transitions animate with the `Animator`'s feature.
    ("Transition", "animation"),
];

// ---- helpers the generic functions above share ---------------------------------------------------------------------------

/// `path` with forward slashes and no trailing slash (a root keeps its own).
pub fn norm_path(path: &str) -> String {
    let p = path.replace('\\', "/");
    let t = p.trim_end_matches('/');
    if t.is_empty() || t.ends_with(':') {
        p
    } else {
        t.to_string()
    }
}

/// `path` under `root` (both normalized): the rest (`""` or `/sub`).
pub fn under_root<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let head = path.get(..root.len())?;
    let same = if cfg!(windows) {
        head.eq_ignore_ascii_case(root)
    } else {
        head == root
    };
    let rest = &path[root.len()..];
    (same && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

/// Whether `path` is absolute on Windows or Unix (`C:/x`, `/x`, `\\server\x`).
pub fn is_absolute_path(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || path.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

/// Whether `class` is a standard action's (`EditCopy`, `FileOpen`, ...).
pub fn is_standard_action(class: &str) -> bool {
    ccl::stdactns::classes()
        .iter()
        .any(|a| a.class_name().eq_ignore_ascii_case(class))
}

/// Whether a picture in the form (`Picture.Data = { ... }`) is an SVG.
pub fn has_svg_picture(rfm_text: &str) -> bool {
    picture_formats(rfm_text).contains(&ccl::picture::ImageFormat::Svg)
}

/// The pure-Rust decoders an animating `Image` needs for the pictures in
/// the form: the platform decoders give only the first frame of an
/// animated PNG or WebP (and WebP may have no system decoder at all).
pub fn animation_decoders(rfm_text: &str) -> Vec<&'static str> {
    use ccl::picture::ImageFormat as F;
    let formats = picture_formats(rfm_text);
    let animates = sets_property(rfm_text, "Animate");
    let mut out = Vec::new();
    for f in formats {
        match f {
            F::WebP => out.push("image-webp"),
            F::Png if animates => out.push("image-png"),
            F::Gif if animates => out.push("image-gif"),
            _ => {}
        }
    }
    out
}

/// Whether a line of `rfm_text` sets property `name` (`  Name = ...`).
pub fn sets_property(rfm_text: &str, name: &str) -> bool {
    rfm_text.lines().any(|l| {
        l.trim_start()
            .split_once('=')
            .is_some_and(|(head, _)| head.trim().eq_ignore_ascii_case(name))
    })
}

/// `text` with each whole-word `old` (not part of a longer identifier)
/// replaced by `new`.
pub fn replace_word(text: &str, old: &str, new: &str) -> String {
    if old.is_empty() || old == new {
        return text.to_string();
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (i, _) in text.match_indices(old) {
        if i < last
            || word(text[..i].chars().next_back())
            || word(text[i + old.len()..].chars().next())
        {
            continue;
        }
        out.push_str(&text[last..i]);
        out.push_str(new);
        last = i + old.len();
    }
    out.push_str(&text[last..]);
    out
}

/// Whether this process got `CCL_PATH` from its environment (not from
/// [`export_ccl_path`]).
pub static CCL_PATH_INHERITED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The formats of the pictures in the form (`... = { ... }` data).
pub fn picture_formats(rfm_text: &str) -> Vec<ccl::picture::ImageFormat> {
    let mut out = Vec::new();
    let mut lines = rfm_text.lines();
    while let Some(line) = lines.next() {
        if !line.trim_end().ends_with("= {") {
            continue;
        }
        // The first bytes are enough to tell the format.
        let mut hex = String::new();
        for l in lines.by_ref() {
            let t = l.trim();
            if t.starts_with('}') {
                break;
            }
            if hex.len() < 2048 {
                hex.push_str(t);
            }
        }
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks(2)
            .filter_map(|p| {
                std::str::from_utf8(p)
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .collect();
        // `Picture.Data` starts with the graphic's class name (a length
        // byte and the name) and the file's size; icons and glyphs do not.
        let n = bytes.first().copied().unwrap_or(0) as usize;
        let tagged = (n > 0
            && bytes.len() > 1 + n + 4
            && bytes[1..1 + n].iter().all(u8::is_ascii_alphanumeric))
        .then(|| &bytes[1 + n + 4..]);
        if let Some(f) =
            ccl::picture::sniff(&bytes).or_else(|| tagged.and_then(ccl::picture::sniff))
            && !out.contains(&f)
        {
            out.push(f);
        }
    }
    out
}

// ---- the code generation of the language that designs forms --------------------------------------------------------------

const NO_PROVIDER: &str = "no language is registered that generates project code";

/// What the designer asks of the language whose units it writes (Rust's, today): see [`set_provider`].
pub trait CodegenProvider: Sync {
    fn project_main_rs(&self, units: &[Unit]) -> String;
    fn project_is_managed(&self, text: &str) -> bool;
    fn project_modules(&self, text: &str) -> Vec<String>;
    fn project_auto_created(&self, text: &str) -> Vec<(String, String)>;
    fn project_add_unit(&self, text: &str, unit: &Unit) -> Option<String>;
    fn project_add_unit_first(&self, text: &str, unit: &Unit) -> Option<String>;
    fn project_remove_unit(&self, text: &str, module: &str) -> Option<String>;
    fn project_upgrade_legacy(&self, text: &str, form_struct: &str) -> Option<String>;
    fn project_unit_for(&self, rfm: &Path, rfm_text: &str) -> Option<Unit>;
    fn style_style_of(&self, main: &str) -> Option<String>;
    fn style_style_file_of(&self, main: &str) -> Option<String>;
    fn style_has_style(&self, main: &str) -> bool;
    fn style_with_style(&self, main: &str, style: Option<&str>) -> Option<String>;
    fn style_with_style_file(&self, main: &str, style: &str, file: &str) -> Option<String>;
    fn companion_path(&self, rfm: &Path) -> PathBuf;
    fn handler_fn_name(&self, method: &str) -> String;
    fn event_args_type_for(&self, app: &ccl::App, class: &str, event: &str) -> &'static str;
    fn event_args_type(&self, event: &str) -> &'static str;
    fn new_file(&self, form: &str, rfm: &str) -> String;
    fn sender_type_for(&self, app: &ccl::App, class: &str) -> String;
    fn ensure_typed_handler(
        &self,
        path: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize>;
    fn form_struct_name(&self, text: &str) -> Option<String>;
    fn form_struct_for(&self, form: &str) -> String;
    fn sync_form_struct(
        &self,
        path: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool>;
    fn unit_handlers(&self, text: &str) -> Vec<UnitHandler>;
    fn same_type(&self, a: &str, b: &str) -> bool;
    fn find_project(&self, rfm: &Path) -> Option<PathBuf>;
    fn cargo_toml(&self, name: &str) -> String;
    fn with_icon_registrations(&self, main: &str, names: &[&str]) -> Option<String>;
    fn with_feature_registrations(&self, main: &str, features: &[&str]) -> Option<String>;
    fn project_features(&self, dir: &Path, rfm: &Path, manifest: &str) -> Vec<&'static str>;
    fn project_widgetset(&self, manifest: &str) -> &'static str;
    fn with_project_widgetset(&self, manifest: &str, gtk: bool) -> Option<String>;
    fn with_unix_gtk(&self, manifest: &str) -> Option<String>;
    fn lean_ccl_dependency(&self, manifest: &str, features: &[&str]) -> Option<String>;
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf>;
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>>;
    fn sync_handlers(
        &self,
        unit: &Path,
        form: &str,
        handlers: &[(String, String, &str, String)],
    ) -> std::io::Result<()>;
    fn with_fast_release_profile(&self, manifest: &str) -> Option<String>;
    fn with_dev_profile(&self, manifest: &str) -> Option<String>;
    fn with_release_profile(&self, manifest: &str) -> Option<String>;
}

static PROVIDER: OnceLock<&'static dyn CodegenProvider> = OnceLock::new();

/// Registers the code generation the forwarding functions use (idempotent: the first one stays).
pub fn set_provider(p: &'static dyn CodegenProvider) {
    let _ = PROVIDER.set(p);
}

pub fn provider() -> Option<&'static dyn CodegenProvider> {
    if PROVIDER.get().is_none() {
        // The built-in languages register their code generation when the registry is first used.
        let _ = crate::lang::all();
    }
    PROVIDER.get().copied()
}

pub fn companion_path(rfm: &Path) -> PathBuf {
    match provider() {
        Some(p) => p.companion_path(rfm),
        None => rfm.with_extension("rs"),
    }
}

pub fn handler_fn_name(method: &str) -> String {
    match provider() {
        Some(p) => p.handler_fn_name(method),
        None => method.to_string(),
    }
}

pub fn event_args_type_for(app: &ccl::App, class: &str, event: &str) -> &'static str {
    match provider() {
        Some(p) => p.event_args_type_for(app, class, event),
        None => "",
    }
}

pub fn event_args_type(event: &str) -> &'static str {
    match provider() {
        Some(p) => p.event_args_type(event),
        None => "",
    }
}

pub fn new_file(form: &str, rfm: &str) -> String {
    match provider() {
        Some(p) => p.new_file(form, rfm),
        None => String::new(),
    }
}

pub fn sender_type_for(app: &ccl::App, class: &str) -> String {
    match provider() {
        Some(p) => p.sender_type_for(app, class),
        None => String::new(),
    }
}

pub fn ensure_typed_handler(
    path: &Path,
    form: &str,
    method: &str,
    event: &str,
    args: &str,
    sender: &str,
) -> std::io::Result<usize> {
    match provider() {
        Some(p) => p.ensure_typed_handler(path, form, method, event, args, sender),
        None => Ok(0),
    }
}

pub fn form_struct_name(text: &str) -> Option<String> {
    match provider() {
        Some(p) => p.form_struct_name(text),
        None => None,
    }
}

pub fn form_struct_for(form: &str) -> String {
    match provider() {
        Some(p) => p.form_struct_for(form),
        None => form.to_string(),
    }
}

pub fn sync_form_struct(
    path: &Path,
    form: &str,
    fields: &[(String, String)],
) -> std::io::Result<bool> {
    match provider() {
        Some(p) => p.sync_form_struct(path, form, fields),
        None => Ok(false),
    }
}

pub fn unit_handlers(text: &str) -> Vec<UnitHandler> {
    match provider() {
        Some(p) => p.unit_handlers(text),
        None => Vec::new(),
    }
}

pub fn same_type(a: &str, b: &str) -> bool {
    match provider() {
        Some(p) => p.same_type(a, b),
        None => a == b,
    }
}

pub fn find_project(rfm: &Path) -> Option<PathBuf> {
    match provider() {
        Some(p) => p.find_project(rfm),
        None => None,
    }
}

pub fn cargo_toml(name: &str) -> String {
    match provider() {
        Some(p) => p.cargo_toml(name),
        None => String::new(),
    }
}

pub fn with_icon_registrations(main: &str, names: &[&str]) -> Option<String> {
    match provider() {
        Some(p) => p.with_icon_registrations(main, names),
        None => None,
    }
}

pub fn with_feature_registrations(main: &str, features: &[&str]) -> Option<String> {
    match provider() {
        Some(p) => p.with_feature_registrations(main, features),
        None => None,
    }
}

pub fn project_features(dir: &Path, rfm: &Path, manifest: &str) -> Vec<&'static str> {
    match provider() {
        Some(p) => p.project_features(dir, rfm, manifest),
        None => Vec::new(),
    }
}

pub fn project_widgetset(manifest: &str) -> &'static str {
    match provider() {
        Some(p) => p.project_widgetset(manifest),
        None => "",
    }
}

pub fn with_project_widgetset(manifest: &str, gtk: bool) -> Option<String> {
    match provider() {
        Some(p) => p.with_project_widgetset(manifest, gtk),
        None => None,
    }
}

pub fn with_unix_gtk(manifest: &str) -> Option<String> {
    match provider() {
        Some(p) => p.with_unix_gtk(manifest),
        None => None,
    }
}

pub fn lean_ccl_dependency(manifest: &str, features: &[&str]) -> Option<String> {
    match provider() {
        Some(p) => p.lean_ccl_dependency(manifest, features),
        None => None,
    }
}

pub fn create_project(dir: &Path, form: &str) -> std::io::Result<PathBuf> {
    match provider() {
        Some(p) => p.create_project(dir, form),
        None => Err(std::io::Error::other(NO_PROVIDER)),
    }
}

pub fn ensure_project_files(dir: &Path, rfm: &Path, form: &str) -> std::io::Result<Vec<PathBuf>> {
    match provider() {
        Some(p) => p.ensure_project_files(dir, rfm, form),
        None => Ok(Vec::new()),
    }
}

pub fn sync_handlers(
    unit: &Path,
    form: &str,
    handlers: &[(String, String, &str, String)],
) -> std::io::Result<()> {
    match provider() {
        Some(p) => p.sync_handlers(unit, form, handlers),
        None => Ok(()),
    }
}

pub fn with_fast_release_profile(manifest: &str) -> Option<String> {
    match provider() {
        Some(p) => p.with_fast_release_profile(manifest),
        None => None,
    }
}

pub fn with_dev_profile(manifest: &str) -> Option<String> {
    match provider() {
        Some(p) => p.with_dev_profile(manifest),
        None => None,
    }
}

pub fn with_release_profile(manifest: &str) -> Option<String> {
    match provider() {
        Some(p) => p.with_release_profile(manifest),
        None => None,
    }
}

// ---- the external editor and the rest of what this module always held --------------------------------------------------------

/// The external editor chosen in Tools > Options (`None`: the
/// environment's, else `code`).
static EDITOR_OVERRIDE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sets (or, with an empty command, clears) the editor's override.
pub fn set_editor_command(command: &str) {
    if let Ok(mut c) = EDITOR_OVERRIDE.lock() {
        *c = Some(command.trim().to_string()).filter(|c| !c.is_empty());
    }
}

/// The external editor command: `FINAL_FORGE_EDITOR` (or the older
/// `CCL_IDE_EDITOR`), else VS Code's `code`.
pub fn editor_command() -> String {
    if let Some(c) = EDITOR_OVERRIDE.lock().ok().and_then(|c| c.clone()) {
        return c;
    }
    ["FINAL_FORGE_EDITOR", "CCL_IDE_EDITOR"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "code".to_string())
}

/// Where the external editor's program is: the command itself when it is a
/// path, else the first match on `PATH` (with the `PATHEXT` extensions on
/// Windows, where `code` is `code.cmd`).
pub fn find_editor() -> Option<std::path::PathBuf> {
    // The setting may carry arguments (`code --reuse-window`): only its first word is the program.
    let editor = editor_command();
    let words = crate::lang::split_words(&editor);
    find_program(words.first().map(String::as_str).unwrap_or(&editor))
}

fn find_program(command: &str) -> Option<std::path::PathBuf> {
    crate::lang::find_on_path(command)
}

/// Opens `path` at `line` in the external editor (`code -g path:line`).
/// The editor runs detached; errors starting it are returned.
pub fn open_in_editor(path: &Path, line: Option<usize>) -> std::io::Result<()> {
    open_in_project(None, path, line)
}

/// Opens `path` at `line` with the folder of its Cargo `project` (so
/// rust-analyzer sees the workspace and completes code): `code <project>
/// -g <file>:<line>`.  An open window with that folder is reused.
pub fn open_in_project(
    project: Option<&Path>,
    path: &Path,
    line: Option<usize>,
) -> std::io::Result<()> {
    let editor = editor_command();
    let (program, args) = editor_invocation(&editor, project, path, line)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
    // No `cmd /C`: its quoting is not the C runtime's (KIT-15).  std starts a `.cmd` file itself and
    // refuses an argument it cannot pass safely.
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let mut child = cmd.spawn()?;
    // The editor's command line hands over and exits: reaped here, not left as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The program and arguments that open `path` (at `line`) in `editor` (a setting such as `code
/// --reuse-window`), the folder of `project` first: `<project> -g <file>:<line>`.  `Err`: the program
/// was not found.
pub fn editor_invocation(
    editor: &str,
    project: Option<&Path>,
    path: &Path,
    line: Option<usize>,
) -> Result<(std::path::PathBuf, Vec<std::ffi::OsString>), String> {
    let mut words = crate::lang::split_words(editor).into_iter();
    let name = words.next().unwrap_or_else(|| editor.to_string());
    let program = crate::lang::find_on_path(&name)
        .ok_or_else(|| format!("`{name}` was not found on PATH"))?;
    let mut args: Vec<std::ffi::OsString> = words.map(Into::into).collect();
    if let Some(p) = project.filter(|p| *p != path) {
        args.push(p.as_os_str().to_os_string());
    }
    if line.is_some() {
        args.push("-g".into());
    }
    args.push(match line {
        Some(l) => format!("{}:{l}", path.display()).into(),
        None => path.as_os_str().to_os_string(),
    });
    Ok((program, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff_kit01_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_valid_ccl_checkout_named_by_the_project_is_left_alone() {
        let d = temp("valid");
        std::fs::create_dir_all(d.join("crates/ccl")).unwrap();
        std::fs::write(
            d.join("crates/ccl/Cargo.toml"),
            "[package]\nname = \"ccl\"\n",
        )
        .unwrap();
        let root = norm_path(&d.to_string_lossy());
        let m = format!("[dependencies]\nccl = {{ path = \"{root}/crates/ccl\" }}\n");
        assert_eq!(with_ccl_path_checked(&m, "/opt/other-ccl", false), None);
        assert!(with_ccl_path_checked(&m, "/opt/other-ccl", true).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_ccl_path_is_repointed() {
        let m = "[dependencies]\nccl = { path = \"/nonexistent/old/ccl/crates/ccl\" }\n";
        let (new, old) = with_ccl_path_checked(m, "/opt/ccl", false).unwrap();
        assert!(new.contains("/opt/ccl/crates/ccl"));
        assert_eq!(old, "/nonexistent/old/ccl");
    }

    #[test]
    fn syncing_the_ccl_path_writes_atomically_and_reports_old_and_new() {
        let d = temp("sync");
        std::fs::write(
            d.join("Cargo.toml"),
            "[dependencies]\nccl = { path = \"/nonexistent/old/ccl/crates/ccl\" }\n",
        )
        .unwrap();
        let (old, new) = sync_ccl_path(&d, true).unwrap().unwrap();
        assert_eq!(old, "/nonexistent/old/ccl");
        assert!(
            std::fs::read_to_string(d.join("Cargo.toml"))
                .unwrap()
                .contains(&new)
        );
        assert!(!d.join("Cargo.toml.ff-tmp").exists());
        assert_eq!(sync_ccl_path(&d, true).unwrap(), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn with_ccl_path_keeps_crlf_and_bom() {
        let m = "[package]\nname = \"a\"\n\n[dependencies]\nccl = { path = \"/nonexistent/old/crates/ccl\" }\n"
            .replace('\n', "\r\n");
        let new = with_ccl_path(&m, "/opt/ccl").unwrap();
        assert!(!new.replace("\r\n", "").contains('\n'), "{new:?}");
        assert_eq!(with_ccl_path(&new, "/opt/ccl"), None);
        let bom = "\u{FEFF}[dependencies]\nccl = { path = \"/nonexistent/old/crates/ccl\" }\n";
        assert!(
            with_ccl_path(bom, "/opt/ccl")
                .unwrap()
                .starts_with('\u{FEFF}')
        );
    }

    #[test]
    fn the_editor_setting_may_carry_arguments() {
        let sh = if cfg!(windows) { "cmd" } else { "sh" };
        let (program, args) = editor_invocation(
            &format!("{sh} --reuse-window"),
            Some(Path::new("/p")),
            Path::new("/p/a&b.rs"),
            Some(3),
        )
        .unwrap();
        assert!(program.to_string_lossy().contains(sh));
        let args: Vec<_> = args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(args[0], "--reuse-window");
        assert_eq!(args[1], "/p");
        assert_eq!(args[2], "-g");
        assert!(args[3].ends_with("a&b.rs:3"));
        assert!(editor_invocation("no-such-editor-xyz", None, Path::new("/a"), None).is_err());
    }

    #[test]
    fn package_names_are_ones_cargo_accepts() {
        let name = |d: &str| package_name(Path::new(d));
        assert_eq!(name("/x/My App"), "my-app");
        assert_eq!(name("/x/test"), "app-test");
        assert_eq!(name("/x/Fn"), "app-fn");
        assert_eq!(name("/x/3d"), "app-3d");
        assert_eq!(name("/x/tests"), "tests");
        assert_eq!(name("/x/Проект"), "app");
        assert_eq!(name("/x/my  app"), "my-app");
        assert_eq!(name("/x/a_-_b"), "a-b");
    }

    #[test]
    fn programs_are_found_on_the_path() {
        let shell = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(find_program(shell).is_some());
        assert!(find_program("ccl-no-such-editor-xyz").is_none());
        assert!(find_program("/no/such/dir/code").is_none());
    }
}
