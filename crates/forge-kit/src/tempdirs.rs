//! Per-user private folders for temporary files and unpredictable file names (XCUT-02, XCUT-01).
//!
//! On Linux and macOS the system temp folder is shared by every user, and a name that is
//! fixed or easy to guess in it can be planted by another user.  [`private_temp_dir`] returns
//! a folder that only the current user can enter; files in it can then have fixed names.
//! [`unique_name`] makes names no one can guess for the cases that must stay in a shared place.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// The current user's private temporary folder, made on first use and the same for the life of
/// the process: `<cache folder>/final-forge/tmp` (Unix; mode 0700), `%TEMP%\FinalForge`
/// (Windows, where the temp folder is per user already).  When no home folder is known, or the
/// folder is not safe to use (a link, or owned by someone else), a fresh private folder with a
/// random name in the system temp folder.
pub fn private_temp_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let preferred = preferred_base();
        if let Some(p) = &preferred
            && ensure_private(p)
        {
            return p.clone();
        }
        fresh_private_dir().unwrap_or_else(|| std::env::temp_dir().join("final-forge-private"))
    })
    .clone()
}

/// The system temp folder, made when it is missing: a fresh `TMPDIR` need not exist yet.
pub fn system_temp_dir() -> PathBuf {
    let d = std::env::temp_dir();
    let _ = std::fs::create_dir_all(&d);
    d
}

/// A folder named `name` inside [`private_temp_dir`] (made, private).
pub fn private_subdir(name: &str) -> PathBuf {
    let d = private_temp_dir().join(name);
    let _ = make_dir(&d);
    d
}

/// `<prefix>-<pid>-<time>-<n>.<ext>`: a name that cannot be guessed ahead, for a file that has to
/// be made in a shared folder (create it with `create_new`).
pub fn unique_name(prefix: &str, ext: &str) -> String {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!("{prefix}-{}-{nanos:x}-{n}", std::process::id());
    if ext.is_empty() {
        name
    } else {
        format!("{name}.{ext}")
    }
}

/// Deletes the files in `dir` whose name `matches` and that were last changed more than `days`
/// days ago (best effort; errors are ignored).
pub fn remove_older_than(dir: &Path, days: u64, matches: impl Fn(&str) -> bool) {
    let limit = std::time::Duration::from_secs(days * 24 * 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > limit);
        if old && matches(&name) && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn preferred_base() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        Some(std::env::temp_dir().join("FinalForge"))
    }
    #[cfg(not(windows))]
    {
        let non_empty = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let cache = non_empty("XDG_CACHE_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| non_empty("HOME").map(|h| h.join(".cache")))?;
        Some(cache.join("final-forge").join("tmp"))
    }
}

/// Makes `dir` (and its parents) when missing; the last folder with mode 0700 on Unix.
fn make_dir(dir: &Path) -> std::io::Result<()> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[allow(unused_mut)]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    match b.create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// Makes `dir` and checks that it is a real folder (not a link) of this user that others cannot
/// enter.
fn ensure_private(dir: &Path) -> bool {
    if make_dir(dir).is_err() {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if !meta.file_type().is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if let Some(me) = current_uid()
            && meta.uid() != me
        {
            return false;
        }
        if meta.mode() & 0o077 != 0
            && std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).is_err()
        {
            return false;
        }
    }
    true
}

/// The user id of this process (Linux: the owner of `/proc/self`); `None` where it is unknown.
#[cfg(unix)]
fn current_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

/// A new folder with a random name in the system temp folder (never reused, mode 0700).
fn fresh_private_dir() -> Option<PathBuf> {
    for _ in 0..100 {
        let dir = system_temp_dir().join(unique_name("final-forge", ""));
        #[allow(unused_mut)]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&dir) {
            Ok(()) => return Some(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_names_differ() {
        assert_ne!(unique_name("a", "txt"), unique_name("a", "txt"));
        assert!(unique_name("a", "txt").ends_with(".txt"));
    }

    #[test]
    fn ide_temp_dir_is_private() {
        let d = private_temp_dir();
        assert!(d.is_dir());
        assert_ne!(d, std::env::temp_dir().join("FinalForge"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let m = std::fs::metadata(&d).unwrap();
            assert_eq!(m.permissions().mode() & 0o777, 0o700);
            if let Some(me) = current_uid() {
                assert_eq!(m.uid(), me);
            }
        }
    }

    #[test]
    fn a_folder_of_a_link_is_refused() {
        #[cfg(unix)]
        {
            let base =
                std::env::temp_dir().join(format!("ff-tempdirs-link-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).unwrap();
            let real = base.join("real");
            std::fs::create_dir(&real).unwrap();
            let link = base.join("link");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            assert!(!ensure_private(&link));
            let _ = std::fs::remove_dir_all(&base);
        }
    }
}
