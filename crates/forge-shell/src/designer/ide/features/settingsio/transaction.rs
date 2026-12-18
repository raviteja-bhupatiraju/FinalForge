use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_IMPORT: AtomicU64 = AtomicU64::new(0);

struct Staging {
    dir: PathBuf,
    preserve: bool,
}

impl Staging {
    fn new(root: &Path) -> Result<Self, String> {
        loop {
            let id = NEXT_IMPORT.fetch_add(1, Ordering::Relaxed);
            let dir = root.join(format!(".import-{}-{id}", std::process::id()));
            let created = {
                #[cfg(unix)]
                {
                    fs::DirBuilder::new().mode(0o700).create(&dir)
                }
                #[cfg(not(unix))]
                {
                    fs::create_dir(&dir)
                }
            };
            match created {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        preserve: false,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Could not create {}: {e}", dir.display())),
            }
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.preserve
            && let Err(e) = fs::remove_dir_all(&self.dir)
        {
            eprintln!(
                "Could not remove import staging folder {}: {e}",
                self.dir.display()
            );
        }
    }
}

struct Replacement {
    target: PathBuf,
    staged: PathBuf,
    backup: Option<PathBuf>,
    installed: bool,
}

impl Replacement {
    fn install(&mut self) -> Result<(), String> {
        match fs::symlink_metadata(&self.target) {
            Ok(meta) => {
                if meta.is_dir() {
                    return Err(format!(
                        "Could not replace directory {}",
                        self.target.display()
                    ));
                }
                let permissions = if meta.is_symlink() {
                    fs::metadata(&self.target)
                        .map_err(|e| format!("Could not inspect {}: {e}", self.target.display()))?
                        .permissions()
                } else {
                    meta.permissions()
                };
                fs::set_permissions(&self.staged, permissions).map_err(|e| {
                    format!(
                        "Could not preserve permissions of {}: {e}",
                        self.target.display()
                    )
                })?;
                let backup = self.staged.with_extension("backup");
                fs::rename(&self.target, &backup)
                    .map_err(|e| format!("Could not back up {}: {e}", self.target.display()))?;
                self.backup = Some(backup);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not inspect {}: {e}", self.target.display())),
        }
        fs::rename(&self.staged, &self.target)
            .map_err(|e| format!("Could not write {}: {e}", self.target.display()))?;
        self.installed = true;
        Ok(())
    }

    fn restore(&self) -> io::Result<()> {
        if self.installed {
            fs::remove_file(&self.target)?;
        }
        if let Some(backup) = &self.backup {
            fs::rename(backup, &self.target)?;
        }
        Ok(())
    }
}

pub(super) fn replace_files<'a>(
    root: &Path,
    files: impl IntoIterator<Item = (PathBuf, &'a str)>,
) -> Result<(), String> {
    let mut staging = Staging::new(root)?;
    let mut replacements = Vec::new();
    for (index, (target, text)) in files.into_iter().enumerate() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        let staged = staging.dir.join(index.to_string());
        fs::write(&staged, text)
            .map_err(|e| format!("Could not stage {}: {e}", target.display()))?;
        replacements.push(Replacement {
            target,
            staged,
            backup: None,
            installed: false,
        });
    }
    for index in 0..replacements.len() {
        if let Err(mut error) = replacements[index].install() {
            for replacement in replacements[..=index].iter().rev() {
                if let Err(e) = replacement.restore() {
                    staging.preserve = true;
                    error.push_str(&format!(
                        "; could not restore {}: {e}",
                        replacement.target.display()
                    ));
                }
            }
            if staging.preserve {
                error.push_str(&format!(
                    "; original backups retained in {}",
                    staging.dir.display()
                ));
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn staging_directory_is_private_even_with_a_permissive_umask() {
        let staging = Staging::new(&crate::tempdirs::system_temp_dir()).unwrap();

        let mode = fs::metadata(&staging.dir).unwrap().permissions().mode();

        assert_eq!(
            mode & 0o077,
            0,
            "staged settings must be inaccessible to other users"
        );
    }

    #[test]
    fn replacing_private_settings_preserves_their_permissions() {
        let root = Staging::new(&crate::tempdirs::system_temp_dir()).unwrap();
        let target = root.dir.join("settings.txt");
        fs::write(&target, "original secret").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

        replace_files(&root.dir, [(target.clone(), "retained secret")]).unwrap();

        assert_eq!(fs::read_to_string(&target).unwrap(), "retained secret");
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
