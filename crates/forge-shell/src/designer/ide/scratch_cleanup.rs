use super::*;

impl Ide {
    /// Moves stale non-Cargo scratch build output aside before removing it on a worker.
    pub fn drop_foreign_target(dir: &std::path::Path) {
        let base = Self::scratch_base();
        let prefix = "stale-target-";
        let target = dir.join("target");
        let mut ours = None;
        if !dir.join("Cargo.toml").exists() && target.is_dir() {
            if let Err(error) = std::fs::create_dir_all(&base) {
                eprintln!(
                    "Could not prepare scratch cleanup folder {}: {error}",
                    base.display()
                );
                return;
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let stale = base.join(format!("{prefix}{}-{stamp}", std::process::id()));
            match move_dir(&target, &stale) {
                Ok(()) => ours = Some(stale),
                Err(error) => {
                    let text = format!(
                        "Could not move stale scratch build output {}: {error}",
                        target.display()
                    );
                    eprintln!("{text}");
                    super::notifications::post_from_worker(
                        super::notifications::Severity::Error,
                        "Scratch cleanup",
                        text,
                    );
                }
            }
        }
        let mut doomed: Vec<std::path::PathBuf> = std::fs::read_dir(&base)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
            .map(|e| e.path())
            .collect();
        if let Some(o) = ours
            && !doomed.contains(&o)
        {
            doomed.push(o);
        }
        if !doomed.is_empty() {
            std::thread::spawn(move || {
                for d in doomed {
                    if let Err(error) = std::fs::remove_dir_all(&d) {
                        let text = format!(
                            "Could not remove stale scratch build output {}: {error}",
                            d.display()
                        );
                        eprintln!("{text}");
                        super::notifications::post_from_worker(
                            super::notifications::Severity::Error,
                            "Scratch cleanup",
                            text,
                        );
                    }
                }
            });
        }
    }
}

/// Renames `from` to `to`; across filesystems (where rename fails) it copies the tree and removes
/// the source. A failed copy removes the partial `to` and leaves `from` untouched.
fn move_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => copy_dir(from, to)
            .inspect_err(|_| drop(std::fs::remove_dir_all(to)))
            .and_then(|()| std::fs::remove_dir_all(from)),
        done => done,
    }
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dst = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &dst)?;
        } else if kind.is_symlink() {
            copy_link(&entry.path(), &dst)?;
        } else {
            std::fs::copy(entry.path(), &dst)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_link(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_link(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::copy(from, to).map(drop)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::move_dir;
    use std::os::unix::fs::MetadataExt;

    /// `/dev/shm` is a tmpfs, so a move from there into the temp folder crosses filesystems.
    #[test]
    fn moving_a_folder_across_filesystems_copies_it_and_removes_the_source() {
        let shm = std::path::Path::new("/dev/shm");
        let home = std::env::temp_dir().join(format!("ff-move-dir-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        if !shm.is_dir() || shm.metadata().unwrap().dev() == home.metadata().unwrap().dev() {
            std::fs::remove_dir_all(&home).ok();
            return; // no second filesystem here: the test cannot cross one
        }
        let from = shm.join(format!("ff-move-src-{}", std::process::id()));
        std::fs::create_dir_all(from.join("deep/er")).unwrap();
        std::fs::write(from.join("a.txt"), "a").unwrap();
        std::fs::write(from.join("deep/er/b.txt"), "b").unwrap();
        std::os::unix::fs::symlink("a.txt", from.join("link")).unwrap();
        let to = home.join("moved");
        assert!(
            std::fs::rename(&from, &to).is_err(),
            "the folders are on different filesystems"
        );
        move_dir(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read_to_string(to.join("a.txt")).unwrap(), "a");
        assert_eq!(
            std::fs::read_to_string(to.join("deep/er/b.txt")).unwrap(),
            "b"
        );
        assert_eq!(
            std::fs::read_link(to.join("link")).unwrap().to_str(),
            Some("a.txt")
        );
        std::fs::remove_dir_all(&home).ok();
    }
}
