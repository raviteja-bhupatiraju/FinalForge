//! Writing files so that a crash, a full disk or a second program never
//! leaves a half-written file behind (XCUT-04).
//!
//! [`write_atomic`] writes to a uniquely named temporary file in the same
//! folder, flushes it to disk and renames it over the target.  A symbolic
//! link as target is written through (the link stays a link) and the
//! permissions of an existing file are kept.  [`write_atomic_private`] is the
//! same for files that only the user may read (mode `0600` from the start on
//! Unix).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

/// A temporary file name beside `target`: `.<name>.<pid>.<n>.tmp`.  It starts
/// with a dot so that tree walks that hide dot files do not show it.
pub fn temp_sibling(target: &Path) -> PathBuf {
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = target
        .file_name()
        .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().to_string());
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

/// The file to write: a symbolic link is followed so that it stays a link.
fn resolve(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(path),
        Ok(_) => Ok(path.to_path_buf()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path.to_path_buf()),
        Err(e) => Err(e),
    }
}

fn create_temp(tmp: &Path, private: bool) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let _ = private;
    o.open(tmp)
}

fn write_impl(path: &Path, data: &[u8], private: bool) -> std::io::Result<()> {
    let target = resolve(path)?;
    if let Some(dir) = target.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = temp_sibling(&target);
    // Over an existing file the temporary one is private until it has that file's permissions.
    let mut f = create_temp(&tmp, private || target.exists())?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        if !private && let Ok(m) = std::fs::metadata(&target) {
            let _ = std::fs::set_permissions(&tmp, m.permissions());
        }
        std::fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Writes `data` to `path` through a temporary file and a rename.  Creates
/// missing parent folders.  On error the old file is untouched and no
/// temporary file is left.
pub fn write_atomic(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_impl(path.as_ref(), data.as_ref(), false)
}

/// Like [`write_atomic`] for secrets: the temporary file is created with
/// mode `0600` on Unix (never readable by others, not even for a moment).
pub fn write_atomic_private(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_impl(path.as_ref(), data.as_ref(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ccl-fsutil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn entries(d: &Path) -> usize {
        std::fs::read_dir(d).unwrap().count()
    }

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp() {
        let d = scratch("replace");
        let f = d.join("a.txt");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(entries(&d), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn write_atomic_leaves_no_tmp_on_failure() {
        let d = scratch("fail");
        let target = d.join("dir");
        std::fs::create_dir_all(target.join("inner")).unwrap();
        assert!(write_atomic(&target, b"x").is_err());
        assert_eq!(entries(&d), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn temp_names_are_unique() {
        let t = Path::new("x/y.txt");
        assert_ne!(temp_sibling(t), temp_sibling(t));
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("mode");
        let f = d.join("run.sh");
        std::fs::write(&f, b"a").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        write_atomic(&f, b"b").unwrap();
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_never_shows_a_private_files_text_to_others() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("midway");
        let f = d.join("secrets");
        std::fs::write(&f, b"a").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        let (target, big) = (f.clone(), vec![b'x'; 16 << 20]);
        let writer = std::thread::spawn(move || write_atomic(&target, big).unwrap());
        let mut modes = std::collections::BTreeSet::new();
        while !writer.is_finished() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                if let Ok(m) = e.metadata() {
                    modes.insert(m.permissions().mode() & 0o777);
                }
            }
        }
        writer.join().unwrap();
        assert_eq!(modes.into_iter().collect::<Vec<_>>(), [0o600]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_follows_a_symlink() {
        let d = scratch("link");
        let real = d.join("real.txt");
        let link = d.join("link.txt");
        std::fs::write(&real, b"a").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"b").unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(&real).unwrap(), b"b");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_private_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("private");
        let f = d.join("cred");
        write_atomic_private(&f, b"s").unwrap();
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn denied_temporary_file_does_not_rewrite_the_original() {
        use std::os::unix::fs::PermissionsExt;
        for private in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "ccl-fsutil-denied-{}-{private}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("original");
            std::fs::write(&path, b"original").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let can_create = std::fs::File::create(dir.join("probe"));
            let result = write_impl(&path, b"replacement", private);
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            if can_create.is_ok() {
                std::fs::remove_dir_all(&dir).unwrap();
                continue;
            }
            assert!(
                result.is_err(),
                "an atomic replacement must not truncate in place"
            );
            assert_eq!(std::fs::read(&path).unwrap(), b"original");
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o644
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn failed_link_resolution_keeps_the_symbolic_link() {
        let dir = std::env::temp_dir().join(format!("ccl-fsutil-dangling-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink("missing", &link).unwrap();
        let result = write_atomic(&link, b"replacement");
        assert!(result.is_err());
        assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("missing"));
        assert!(!dir.join("missing").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
