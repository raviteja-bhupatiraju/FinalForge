//! The environment as saved for new processes: on Windows the user's and
//! the machine's variables in the registry (read directly: no `reg.exe`
//! to start), so that a program installed while Final Forge runs (winget
//! and the other installers add their folder to the saved `PATH`) is
//! found without starting the IDE again.

use std::path::PathBuf;

#[cfg(windows)]
mod registry {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut std::ffi::c_void,
            size: *mut u32,
        ) -> i32;
    }

    pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    pub const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    /// A string value, `REG_EXPAND_SZ` ones expanded.
    const RRF_RT_REG_SZ: u32 = 0x2;
    const ERROR_MORE_DATA: i32 = 234;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// String value `value` of key `sub_key` under `root`.
    pub fn string(root: isize, sub_key: &str, value: &str) -> Option<String> {
        let (k, v) = (wide(sub_key), wide(value));
        let mut buf: Vec<u16> = vec![0; 1024];
        loop {
            let mut size = (buf.len() * 2) as u32;
            // SAFETY: the buffer is `size` bytes; the strings end with a 0.
            let r = unsafe {
                RegGetValueW(
                    root,
                    k.as_ptr(),
                    v.as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            match r {
                0 => {
                    let n = (size as usize / 2).min(buf.len());
                    let end = buf[..n].iter().position(|c| *c == 0).unwrap_or(n);
                    return Some(String::from_utf16_lossy(&buf[..end]));
                }
                ERROR_MORE_DATA if buf.len() < 1 << 20 => buf = vec![0; size as usize / 2 + 1],
                _ => return None,
            }
        }
    }
}

const USER_ENV: &str = "Environment";
const MACHINE_ENV: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";

/// Variable `name` as saved for new processes: the user's, else the
/// machine's (Windows); `None` elsewhere.
pub fn saved_var(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use registry::*;
        string(HKEY_CURRENT_USER, USER_ENV, name)
            .or_else(|| string(HKEY_LOCAL_MACHINE, MACHINE_ENV, name))
            .filter(|v| !v.is_empty())
    }
    #[cfg(not(windows))]
    {
        let _ = (name, USER_ENV, MACHINE_ENV);
        None
    }
}

/// The folders of the saved `PATH`: the machine's, then the user's (as
/// Windows makes a new process's `PATH`).
pub fn saved_path() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use registry::*;
        [
            string(HKEY_LOCAL_MACHINE, MACHINE_ENV, "Path"),
            string(HKEY_CURRENT_USER, USER_ENV, "Path"),
        ]
        .into_iter()
        .flatten()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The `PATH` with the saved folders it lacks added at its end, and
/// `extra` (folders installers use) when they exist; `None` when nothing
/// is missing.
pub fn merged_path(
    current: &std::ffi::OsStr,
    saved: &[PathBuf],
    extra: &[PathBuf],
) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(current).collect();
    let same = |a: &PathBuf, b: &PathBuf| {
        if cfg!(windows) {
            a.to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
        } else {
            a == b
        }
    };
    let before = dirs.len();
    for d in saved.iter().chain(extra.iter().filter(|d| d.is_dir())) {
        if !dirs.iter().any(|x| same(x, d)) {
            dirs.push(d.clone());
        }
    }
    (dirs.len() != before)
        .then(|| std::env::join_paths(dirs).ok())
        .flatten()
}

/// Gives this process the folders of the saved `PATH` it lacks (and
/// `extra`), so programs installed since it started are found; whether
/// the `PATH` changed.  Windows only: elsewhere installers put programs
/// in folders the IDE looks in anyway (`~/.cargo/bin`, `~/.local/bin`).
pub fn refresh_path(extra: &[PathBuf]) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let current = std::env::var_os("PATH").unwrap_or_default();
    match merged_path(&current, &saved_path(), extra) {
        Some(p) => {
            // SAFETY: Windows: the standard library guards its environment
            // with a lock, and the IDE reads `PATH` only through it.
            unsafe { std::env::set_var("PATH", p) };
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_path_adds_only_what_is_missing() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let a = std::env::temp_dir();
        let current = std::ffi::OsString::from(format!("{}{sep}/x/y", a.display()));
        assert_eq!(merged_path(&current, std::slice::from_ref(&a), &[]), None);
        let merged = merged_path(
            &current,
            &[PathBuf::from("/new/bin")],
            &[PathBuf::from("/does/not/exist")],
        )
        .unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&merged).collect();
        assert_eq!(dirs, [a, PathBuf::from("/x/y"), PathBuf::from("/new/bin")]);
        if cfg!(windows) {
            // Windows always saves a PATH for the machine.
            assert!(!saved_path().is_empty());
        }
    }
}
