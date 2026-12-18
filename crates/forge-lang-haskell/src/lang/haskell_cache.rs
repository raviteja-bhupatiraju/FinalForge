//! Immutable source repositories let Cabal put CCL in its normal shared store.
//! Cabal, rather than Final Forge, keys compiled packages by GHC and build options.
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use flate2::{Compression, write::GzEncoder};
use sha2::{Digest, Sha256};

use super::capi::Runtime;
use super::capi_cache::RuntimeLock;
use super::haskell_runtime::HaskellRuntime;

pub(super) struct Repository {
    pub path: PathBuf,
    pub version: String,
}

/// `None` is the editor bootstrap before the first native runtime installation.
pub(super) fn publish(runtime: &Runtime) -> io::Result<Option<Repository>> {
    let _lock = RuntimeLock::acquire(&runtime.root)?;
    let native = if cfg!(windows) {
        let mut files = vec![runtime.dll_file()];
        if runtime.dll_implib_file().is_file() {
            files.push(runtime.dll_implib_file());
        }
        files
    } else {
        vec![runtime.lib_file()]
    };
    if native.iter().any(|path| !path.is_file()) {
        return Ok(None);
    }
    runtime.write_haskell_cabal()?;
    let source = runtime.haskell_dir();
    let mut files = vec![PathBuf::from("Ccl.hs"), PathBuf::from("ccl-ffi.cabal")];
    for module in fs::read_to_string(source.join("modules.txt"))?.lines() {
        let module = module.trim();
        if module.is_empty() || module == "Ccl" {
            continue;
        }
        if !module.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid CCL module name",
            ));
        }
        files.push(PathBuf::from(module.replace('.', "/")).with_extension("hs"));
    }
    files.sort();
    files.dedup();
    let mut inputs: Vec<_> = files.iter().map(|path| source.join(path)).collect();
    inputs.extend(native.iter().cloned());
    let digest = fingerprint(&inputs)?;
    // Cabal cannot read a package from a no-index tarball whose entry names pass 100 bytes (it finds
    // no `<package>/ccl-ffi.cabal`), so the version keeps 128 bits of the digest, not all 256.
    let version = format!(
        "0.1.{}",
        digest
            .as_chunks::<2>()
            .0
            .iter()
            .take(8)
            .map(|pair| u16::from_be_bytes(*pair).to_string())
            .collect::<Vec<_>>()
            .join(".")
    );
    let key = format!("{digest:x}");
    let cache = runtime.root.join("haskell-store-v2");
    let destination = cache.join(&key);
    let repository = Repository {
        path: destination.join("repo"),
        version,
    };
    if destination.is_dir() {
        touch(&destination);
        prune(&cache, &destination);
        return Ok(Some(repository));
    }
    // The runtime lock serializes publication and protects the mutable inputs.
    // A fixed staging directory is safe under that lock, including crash recovery.
    let staging = cache.join("pending");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(staging.join("lib"))?;
    fs::create_dir_all(staging.join("repo"))?;
    for path in &native {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Missing native library name"))?;
        fs::copy(path, staging.join("lib").join(name))?;
    }
    let cabal = fs::read_to_string(source.join("ccl-ffi.cabal"))?;
    let libdir = quoted_path(&destination.join("lib"));
    let cabal = cabal
        .lines()
        .map(|line| {
            if line.starts_with("version:") {
                format!("version: {}", repository.version)
            } else if line.trim_start().starts_with("extra-lib-dirs:") {
                format!("    extra-lib-dirs: {libdir}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let package = format!("ccl-ffi-{}", repository.version);
    let archive = File::create(staging.join("repo").join(format!("{package}.tar.gz")))?;
    let mut archive = tar::Builder::new(GzEncoder::new(archive, Compression::default()));
    for path in &files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_mtime(0);
        if path == Path::new("ccl-ffi.cabal") {
            header.set_size(u64::try_from(cabal.len()).map_err(io::Error::other)?);
            header.set_cksum();
            archive.append_data(
                &mut header,
                Path::new(&package).join(path),
                cabal.as_bytes(),
            )?;
        } else {
            let mut file = File::open(source.join(path))?;
            header.set_size(file.metadata()?.len());
            header.set_cksum();
            archive.append_data(&mut header, Path::new(&package).join(path), &mut file)?;
        }
    }
    archive.into_inner()?.finish()?.sync_all()?;
    fs::rename(&staging, &destination)?;
    prune(&cache, &destination);
    Ok(Some(repository))
}

/// How many snapshot directories a store keeps (the one in use included).
const KEEP_ENTRIES: usize = 8;

/// Marks `dir` as used now (best effort), so pruning drops the least recently used.
fn touch(dir: &Path) {
    let _ = File::open(dir).and_then(|f| f.set_modified(std::time::SystemTime::now()));
}

/// Removes the oldest snapshot directories of `store`, keeping the `KEEP_ENTRIES` newest by
/// modification time; `current` and `pending` are never removed.  Call under the store's lock.
fn prune(store: &Path, current: &Path) {
    let Ok(read) = fs::read_dir(store) else {
        return;
    };
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = read
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name() != "pending"
                && e.path() != current
                && e.file_type().is_ok_and(|t| t.is_dir())
        })
        .map(|e| {
            let time = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (time, e.path())
        })
        .collect();
    entries.sort_by_key(|b| std::cmp::Reverse(b.0));
    for (_, path) in entries.into_iter().skip(KEEP_ENTRIES.saturating_sub(1)) {
        let _ = fs::remove_dir_all(path);
    }
}

fn fingerprint(paths: &[PathBuf]) -> io::Result<sha2::digest::Output<Sha256>> {
    let mut hash = Sha256::new();
    hash.update(b"final-forge-haskell-store-v2\0");
    let mut buffer = [0u8; 65536];
    for path in paths {
        let name = path.to_string_lossy();
        hash.update(
            u64::try_from(name.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        );
        hash.update(name.as_bytes());
        let mut file = File::open(path)?;
        hash.update(file.metadata()?.len().to_le_bytes());
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
    }
    Ok(hash.finalize())
}

pub(super) fn quoted_path(path: &Path) -> String {
    format!(
        "\"{}\"",
        path.to_string_lossy()
            .replace('\\', "/")
            .replace('"', "\\\"")
    )
}

/// The `url:` of the project's no-index repository at `relative` inside `project`: absolute when the
/// absolute path is plain (cabal warns that a relative one is fragile), in cabal's documented forms
/// (`file+noindex:C:/...` on Windows, `file+noindex:///...` elsewhere); relative when the path has a
/// space, `%`, `#` or a non-ASCII letter, because cabal does not URI-decode these paths.
pub(super) fn repository_url(project: &Path, relative: &str) -> String {
    let absolute = project.join(relative).to_string_lossy().replace('\\', "/");
    let plain = project.is_absolute() && absolute.is_ascii() && !absolute.contains([' ', '%', '#']);
    match absolute.strip_prefix('/') {
        _ if !plain => format!("file+noindex:./{relative}"),
        Some(rest) => format!("file+noindex:///{rest}"),
        None => format!("file+noindex:{absolute}"),
    }
}

impl Repository {
    fn configuration(&self, project: &Path) -> io::Result<String> {
        // Cabal does not URI-decode no-index paths: see `repository_url`.
        let key = self
            .path
            .parent()
            .and_then(Path::file_name)
            .ok_or_else(|| io::Error::other("Missing CCL snapshot identity"))?
            .to_string_lossy();
        let relative = format!(".forge/ccl-repo/{key}");
        let root = project.join(".forge/ccl-repo");
        let _lock = RuntimeLock::acquire(&root)?;
        let destination = project.join(&relative);
        if !destination.is_dir() {
            let staging = root.join("pending");
            if staging.exists() {
                fs::remove_dir_all(&staging)?;
            }
            fs::create_dir_all(&staging)?;
            let name = format!("ccl-ffi-{}.tar.gz", self.version);
            fs::copy(self.path.join(&name), staging.join(&name))?;
            fs::rename(staging, &destination)?;
        } else {
            touch(&destination);
        }
        prune(&root, &destination);
        // Only source tarballs are project-local; Cabal shares compiled units
        // by package identity/content and compiler configuration in its store.
        // `-j`: the generated modules compile in parallel (38 s to 16 s measured on Windows); every project
        // writes the same block, so the store still holds one build.
        Ok(format!(
            "repository final-forge-ccl\n  url: {}\nconstraints: ccl-ffi == {}\npackage ccl-ffi\n  ghc-options: -j\n",
            repository_url(project, &relative),
            self.version
        ))
    }
}

pub(super) const BEGIN: &str = "-- final-forge: CCL dependency begin";
const END: &str = "-- final-forge: CCL dependency end";

/// Cheap editor setup: keep a selected repository, or expose seeded sources.
pub(super) fn write_project(dir: &Path, runtime: &Runtime) -> io::Result<bool> {
    if fs::read_to_string(dir.join("cabal.project")).is_ok_and(|text| text.contains(BEGIN)) {
        return Ok(false);
    }
    let dependency = format!(
        "-- Editor bootstrap; the first Forge build installs the shared CCL runtime dependency.\npackages: {}\n",
        quoted_path(&runtime.haskell_dir())
    );
    write_configuration(dir, &dependency)
}

/// Runs after native runtime installation, off the editor thread.
pub(super) fn refresh_project(dir: &Path, runtime: &Runtime) -> io::Result<PathBuf> {
    let repository = publish(runtime)?
        .ok_or_else(|| io::Error::other("The native CCL runtime is not installed"))?;
    write_configuration(dir, &repository.configuration(dir)?)?;
    Ok(repository
        .path
        .parent()
        .ok_or_else(|| io::Error::other("Missing CCL snapshot"))?
        .join("lib"))
}

fn write_configuration(dir: &Path, dependency: &str) -> io::Result<bool> {
    let path = dir.join("cabal.project");
    let mut text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => "packages: ./*.cabal\n".into(),
        Err(error) => return Err(error),
    };
    // Migrate only the old generated four-line preamble; retain appended user settings.
    if text.starts_with("-- Made by Final Forge before each build:") {
        let rest = text.splitn(5, '\n').nth(4).unwrap_or("");
        text = format!("packages: ./*.cabal\n{rest}");
    }
    let eol = super::forms::eol_of(&text);
    let dependency = dependency.replace('\n', eol);
    let block = format!("{BEGIN}{eol}{dependency}{END}{eol}");
    if let Some(start) = text.find(BEGIN) {
        let mut end = text[start..].find(END).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Unclosed Final Forge CCL dependency block",
            )
        })? + start
            + END.len();
        if text[end..].starts_with("\r\n") {
            end += 2;
        } else if text[end..].starts_with('\n') {
            end += 1;
        }
        text.replace_range(start..end, &block);
    } else {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&block);
    }
    super::forms::write_if_changed(&path, &text)
}

#[cfg(test)]
#[path = "haskell_cache_tests.rs"]
mod tests;
