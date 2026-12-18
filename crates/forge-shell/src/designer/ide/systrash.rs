//! The system's recycle bin (Windows), the freedesktop trash (Linux and other Unix) or `~/.Trash`
//! (macOS): where the Projects tree's Delete finally puts what it removed, so it can be found
//! with the tools the user knows (SHELL-03).

use std::path::Path;

/// Moves `path` (a file or a whole folder) to the system's trash.  `path` must be where it
/// originally was, so the trash can offer to put it back there.
pub fn move_to_system_trash(path: &Path) -> std::io::Result<()> {
    imp::move_to_system_trash(path)
}

#[cfg(all(windows, target_pointer_width = "64"))]
mod imp {
    use std::path::Path;

    #[repr(C)]
    struct ShFileOpStructW {
        hwnd: *mut std::ffi::c_void,
        func: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        any_aborted: i32,
        name_mappings: *mut std::ffi::c_void,
        title: *const u16,
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHFileOperationW(op: *mut ShFileOpStructW) -> i32;
    }

    const FO_DELETE: u32 = 0x0003;
    const FOF_SILENT: u16 = 0x0004;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const FOF_ALLOWUNDO: u16 = 0x0040;
    const FOF_NOERRORUI: u16 = 0x0400;

    pub fn move_to_system_trash(path: &Path) -> std::io::Result<()> {
        // The shell wants a full path with backslashes (no `\\?\` prefix), ended by two NULs.
        let full = std::path::absolute(path)?;
        let text = full.to_string_lossy().replace('/', "\\");
        let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
        let from: Vec<u16> = text.encode_utf16().chain([0, 0]).collect();
        let mut op = ShFileOpStructW {
            hwnd: std::ptr::null_mut(),
            func: FO_DELETE,
            from: from.as_ptr(),
            to: std::ptr::null(),
            flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT,
            any_aborted: 0,
            name_mappings: std::ptr::null_mut(),
            title: std::ptr::null(),
        };
        // SAFETY: `op` is a fully initialized SHFILEOPSTRUCTW of the 64-bit layout and `from`
        // (double-NUL terminated) outlives the call.
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 || op.any_aborted != 0 {
            return Err(std::io::Error::other(format!(
                "the recycle bin refused {} (code {code:#x})",
                full.display()
            )));
        }
        Ok(())
    }
}

#[cfg(all(windows, not(target_pointer_width = "64")))]
mod imp {
    use std::path::Path;

    pub fn move_to_system_trash(_path: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other(
            "the recycle bin is not supported on 32-bit Windows",
        ))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;

    pub fn move_to_system_trash(path: &Path) -> std::io::Result<()> {
        let home =
            std::env::var_os("HOME").ok_or_else(|| std::io::Error::other("HOME is not set"))?;
        let dir = std::path::PathBuf::from(home).join(".Trash");
        super::into_folder(&dir, path)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::path::{Path, PathBuf};

    pub fn move_to_system_trash(path: &Path) -> std::io::Result<()> {
        // The desktop's own tool knows every trash (other drives, the desktop's database).
        if let Ok(s) = std::process::Command::new("gio")
            .arg("trash")
            .arg("--")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            && s.success()
        {
            return Ok(());
        }
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or_else(|| std::io::Error::other("HOME is not set"))?;
        super::into_freedesktop_trash(&base.join("Trash"), &std::path::absolute(path)?)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use std::path::Path;

    pub fn move_to_system_trash(_path: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other("no system trash on this platform"))
    }
}

/// Moves `path` into `dir` under a name that is free there (macOS `~/.Trash`).
#[cfg(any(target_os = "macos", test))]
fn into_folder(dir: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".into());
    let mut to = dir.join(&name);
    let mut n = 1;
    while std::fs::symlink_metadata(&to).is_ok() {
        n += 1;
        to = dir.join(format!("{name} {n}"));
    }
    super::project_tree::move_path(path, &to)
}

/// The freedesktop.org trash specification, for the home trash `trash` (`files/` holds the item,
/// `info/<name>.trashinfo` where it came from).  A different drive is copied in.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn into_freedesktop_trash(trash: &Path, path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".into());
    // The info file is made first and exclusively: it reserves the name.
    let mut n = 0;
    let (target, info_file) = loop {
        let candidate = if n == 0 {
            name.clone()
        } else {
            format!("{name}.{n}")
        };
        let info_file = info.join(format!("{candidate}.trashinfo"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_file)
        {
            Ok(mut f) => {
                let text = format!(
                    "[Trash Info]\nPath={}\nDeletionDate={}\n",
                    percent_encode(&path.to_string_lossy()),
                    deletion_date()
                );
                if let Err(e) = f.write_all(text.as_bytes()) {
                    let _ = std::fs::remove_file(&info_file);
                    return Err(e);
                }
                break (files.join(&candidate), info_file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };
    if let Err(e) = super::project_tree::move_path(path, &target) {
        let _ = std::fs::remove_file(&info_file);
        return Err(e);
    }
    Ok(())
}

/// `%XX` for everything but the unreserved characters and `/`.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Now as `YYYY-MM-DDThh:mm:ss` (UTC: the standard library has no local time).
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn deletion_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ff-systrash-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_freedesktop_trash_keeps_the_item_and_where_it_came_from() {
        let d = scratch("fd");
        let item = d.join("my file.txt");
        std::fs::write(&item, "x").unwrap();
        let trash = d.join("Trash");
        into_freedesktop_trash(&trash, &item).unwrap();
        assert!(!item.exists());
        assert_eq!(
            std::fs::read_to_string(trash.join("files/my file.txt")).unwrap(),
            "x"
        );
        let info = std::fs::read_to_string(trash.join("info/my file.txt.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath="));
        assert!(info.contains("my%20file.txt"), "{info}");
        // The same name again gets a name of its own.
        std::fs::write(&item, "y").unwrap();
        into_freedesktop_trash(&trash, &item).unwrap();
        assert_eq!(
            std::fs::read_to_string(trash.join("files/my file.txt.1")).unwrap(),
            "y"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_goes_into_a_folder_with_a_free_name() {
        let d = scratch("mac");
        let item = d.join("dir");
        std::fs::create_dir_all(item.join("sub")).unwrap();
        std::fs::write(item.join("sub/a"), "a").unwrap();
        let bin = d.join(".Trash");
        into_folder(&bin, &item).unwrap();
        assert!(bin.join("dir/sub/a").exists() && !item.exists());
        std::fs::create_dir_all(&item).unwrap();
        into_folder(&bin, &item).unwrap();
        assert!(bin.join("dir 2").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_deletion_date_has_the_spec_shape() {
        let s = deletion_date();
        assert_eq!(s.len(), 19);
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], "T");
    }
}
