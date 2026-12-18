//! Fetching a debug adapter when none is installed (opt-in: the IDE asks
//! first, with the address and size): CodeLLDB's release package (a VS
//! Code `.vsix`, a zip) from GitHub, checked against the SHA-256 GitHub
//! publishes for it, unpacked into Final Forge's data folder
//! (`%LOCALAPPDATA%\FinalForge\debug-adapters\codelldb` on Windows,
//! `~/.local/share/final-forge/debug-adapters/codelldb` elsewhere), where
//! [`super::adapters`] finds it.  The transfer is the IDE's own HTTP client's, as Final
//! Forge's other downloads are.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The GitHub API address of CodeLLDB's latest release.
pub const LATEST_URL: &str = "https://api.github.com/repos/vadimcn/codelldb/releases/latest";

/// Where fetched adapters live.
pub fn adapters_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("FINAL_FORGE_ADAPTERS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("FinalForge").join("debug-adapters"))
    } else {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| crate::lang::home_dir().map(|h| h.join(".local").join("share")))?;
        Some(data.join("final-forge").join("debug-adapters"))
    }
}

/// The folder CodeLLDB is unpacked into.
pub fn codelldb_dir() -> Option<PathBuf> {
    adapters_dir().map(|d| d.join("codelldb"))
}

/// CodeLLDB's adapter when Final Forge fetched it.
pub fn installed_codelldb() -> Option<PathBuf> {
    let p = codelldb_dir()?
        .join("adapter")
        .join(format!("codelldb{}", std::env::consts::EXE_SUFFIX));
    p.is_file().then_some(p)
}

/// The release package names for this platform, newest naming first.
pub fn platform_assets() -> &'static [&'static str] {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => &["codelldb-win32-x64.vsix", "codelldb-x86_64-windows.vsix"],
        ("windows", "aarch64") => &["codelldb-win32-arm64.vsix", "codelldb-aarch64-windows.vsix"],
        ("linux", "x86_64") => &["codelldb-linux-x64.vsix", "codelldb-x86_64-linux.vsix"],
        ("linux", "aarch64") => &["codelldb-linux-arm64.vsix", "codelldb-aarch64-linux.vsix"],
        ("macos", "x86_64") => &["codelldb-darwin-x64.vsix", "codelldb-x86_64-darwin.vsix"],
        ("macos", "aarch64") => &["codelldb-darwin-arm64.vsix", "codelldb-aarch64-darwin.vsix"],
        _ => &[],
    }
}

/// A package of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    /// The SHA-256 GitHub gives for it (lower-case hex), when it does.
    pub sha256: Option<String>,
    /// A checksum file published beside it (`<name>.sha256`).
    pub checksum_url: Option<String>,
}

/// The package of `assets` (first found) in GitHub's release JSON.
pub fn parse_release(release: &Value, assets: &[&str]) -> Option<Release> {
    let list = release.get("assets")?.as_array()?;
    let version = release
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_string();
    for want in assets {
        let Some(a) = list
            .iter()
            .find(|a| a.get("name").and_then(Value::as_str) == Some(want))
        else {
            continue;
        };
        // Only an https address is fetched (and handed to the downloader).
        let url = a
            .get("browser_download_url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))?
            .to_string();
        let size = a.get("size").and_then(Value::as_u64).unwrap_or(0);
        let sha256 = a
            .get("digest")
            .and_then(Value::as_str)
            .and_then(|d| d.strip_prefix("sha256:"))
            .and_then(sha256_text);
        let checksum_url = ["sha256", "sha256sum"].iter().find_map(|ext| {
            let n = format!("{want}.{ext}");
            list.iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some(n.as_str()))
                .and_then(|a| a.get("browser_download_url"))
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://"))
                .map(str::to_string)
        });
        return Some(Release {
            version,
            name: want.to_string(),
            url,
            size,
            sha256,
            checksum_url,
        });
    }
    None
}

/// A SHA-256 as 64 hex digits (lower-cased), or none.
fn sha256_text(h: &str) -> Option<String> {
    (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// Asks GitHub for CodeLLDB's latest release package for this platform.
pub fn query_latest() -> Result<Release, String> {
    let assets = platform_assets();
    if assets.is_empty() {
        return Err(format!(
            "CodeLLDB publishes no package for {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    let body = crate::httpcompat::get_bytes(
        LATEST_URL,
        &[("Accept", "application/vnd.github+json")],
        8 * 1024 * 1024,
        60,
    )
    .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("GitHub's answer: {e}"))?;
    let mut r = parse_release(&v, assets)
        .ok_or_else(|| format!("the latest CodeLLDB release has no {}", assets[0]))?;
    // A checksum file when GitHub gives no digest.
    if r.sha256.is_none()
        && let Some(u) = &r.checksum_url
        && let Ok(o) = crate::httpcompat::get_bytes(u, &[], 64 * 1024, 60)
    {
        r.sha256 = String::from_utf8_lossy(&o)
            .split_whitespace()
            .next()
            .and_then(sha256_text);
    }
    Ok(r)
}

/// Downloads `release` and unpacks it into `dest` (replacing what is
/// there); `report` hears what happens.  Runs a while: call it on a
/// worker thread.  Returns the adapter program.  A package without a
/// published SHA-256 is refused: nothing unchecked is installed.
pub fn download_and_install(
    release: &Release,
    dest: &Path,
    report: &dyn Fn(String),
) -> Result<PathBuf, String> {
    let want = release.sha256.as_deref().ok_or_else(|| {
        format!(
            "GitHub publishes no SHA-256 for {}: it cannot be checked, so it was not installed",
            release.name
        )
    })?;
    let parent = dest.parent().ok_or("no folder for the adapter")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let file = parent.join(format!("{}.download", release.name));
    report(format!(
        "Downloading {} ({:.1} MB)...",
        release.url,
        release.size as f64 / 1_048_576.0
    ));
    let cap = if release.size > 0 {
        release.size.saturating_mul(2)
    } else {
        512 * 1024 * 1024
    };
    if let Err(e) = crate::httpcompat::download(&release.url, &file, cap, 1800) {
        let _ = std::fs::remove_file(&file);
        return Err(format!("the download of {} failed: {e}", release.url));
    }
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    if release.size > 0 && bytes.len() as u64 != release.size {
        let _ = std::fs::remove_file(&file);
        return Err(format!(
            "the download has {} bytes, not the {} GitHub lists",
            bytes.len(),
            release.size
        ));
    }
    report("Checking its SHA-256...".into());
    let got = sha256_hex(&bytes);
    drop(bytes);
    if got != want {
        let _ = std::fs::remove_file(&file);
        return Err(format!(
            "the download's SHA-256 is {got}, not the {want} GitHub publishes: it was not installed"
        ));
    }
    report(format!("Unpacking into {}...", dest.display()));
    let r = unpack_vsix(&file, dest);
    let _ = std::fs::remove_file(&file);
    r?;
    let exe = dest
        .join("adapter")
        .join(format!("codelldb{}", std::env::consts::EXE_SUFFIX));
    if !exe.is_file() {
        return Err(format!(
            "the package held no adapter/codelldb{}",
            std::env::consts::EXE_SUFFIX
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [
            exe.clone(),
            dest.join("lldb").join("bin").join("lldb-server"),
        ] {
            if p.is_file() {
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    Ok(exe)
}

/// Unpacks a `.vsix`'s `extension/` folder into `dest` (made whole or
/// not at all: a half unpacked adapter is never found).
pub fn unpack_vsix(vsix: &Path, dest: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(vsix).map_err(|e| format!("{}: {e}", vsix.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", vsix.display()))?;
    let tmp = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut n = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let Some(rel) = name.strip_prefix("extension/") else {
            continue;
        };
        if entry.is_dir() || !safe_relative(rel) {
            continue;
        }
        let out = tmp.join(rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        #[cfg(unix)]
        let mode = entry.unix_mode();
        let mut f = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| format!("{name}: {e}"))?;
        drop(f);
        // LSPDBG-24: keep the archive's executable bits (helper programs).
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &out,
                std::fs::Permissions::from_mode((mode & 0o755) | 0o600),
            );
        }
        n += 1;
    }
    if n == 0 {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!(
            "{} is not a VS Code extension package",
            vsix.display()
        ));
    }
    // LSPDBG-24: move the old install aside first, so an adapter that is
    // running (its files locked) leaves the old install whole.
    let old = dest.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    let had_old = dest.exists();
    if had_old && std::fs::rename(dest, &old).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err("CodeLLDB is in use: stop debugging and try again".into());
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        if had_old {
            let _ = std::fs::rename(&old, dest);
        }
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("{}: {e}", dest.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(n)
}

/// Whether `rel` (`/`-separated, from an archive) names a file strictly
/// inside the folder it is unpacked into: no root, drive, `.`, `..` or
/// empty part (a trailing `/` is a folder, so not a file either).
fn safe_relative(rel: &str) -> bool {
    !rel.is_empty()
        && rel
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(':'))
}

/// SHA-256 of `data` in lower-case hex.
pub fn sha256_hex(data: &[u8]) -> String {
    sha256(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of `data` (the `sha2` crate).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(&vec![b'a'; 1000]),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn releases_parse_with_their_digest() {
        let rel = json!({
            "tag_name": "v1.12.2",
            "assets": [
                { "name": "codelldb-linux-x64.vsix", "size": 10, "browser_download_url": "https://x/l.vsix" },
                { "name": "codelldb-win32-x64.vsix", "size": 52_000_000, "browser_download_url": "https://x/w.vsix", "digest": "sha256:ABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABAB" }, { "name": "codelldb-linux-arm64.vsix", "size": 10, "browser_download_url": "http://x/insecure.vsix", "digest": "sha256:short" },
                { "name": "codelldb-win32-x64.vsix.sha256", "size": 64, "browser_download_url": "https://x/w.vsix.sha256" },
            ]
        });
        let r = parse_release(&rel, &["codelldb-win32-x64.vsix"]).unwrap();
        assert_eq!(
            (
                r.version.as_str(),
                r.url.as_str(),
                r.size,
                r.sha256.as_deref()
            ),
            (
                "1.12.2",
                "https://x/w.vsix",
                52_000_000,
                Some("abababababababababababababababababababababababababababababababab")
            )
        );
        // Not https, not a whole digest: refused.
        assert!(parse_release(&rel, &["codelldb-linux-arm64.vsix"]).is_none());
        assert_eq!(r.checksum_url.as_deref(), Some("https://x/w.vsix.sha256"));
        let old = parse_release(
            &rel,
            &["codelldb-x86_64-windows.vsix", "codelldb-linux-x64.vsix"],
        )
        .unwrap();
        assert_eq!(
            (old.name.as_str(), old.sha256),
            ("codelldb-linux-x64.vsix", None)
        );
        assert!(parse_release(&rel, &["nope.vsix"]).is_none());
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        assert!(!platform_assets().is_empty());
    }

    #[test]
    fn a_vsix_unpacks_its_extension_folder_only() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rs-vsix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vsix = dir.join("c.vsix");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&vsix).unwrap());
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in [
                ("extension.vsixmanifest", "m"),
                ("extension/adapter/codelldb.exe", "exe"),
                ("extension/lldb/bin/liblldb.dll", "dll"),
                ("extension/../evil.txt", "x"),
                ("extension//abs.txt", "x"),
                ("extension/./dot.txt", "x"),
                ("extension/C:/drive.txt", "x"),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        let dest = dir.join("codelldb");
        assert_eq!(unpack_vsix(&vsix, &dest).unwrap(), 2);
        assert_eq!(
            std::fs::read_to_string(dest.join("adapter").join("codelldb.exe")).unwrap(),
            "exe"
        );
        assert!(
            dest.join("lldb/bin/liblldb.dll").is_file()
                && !dir.join("evil.txt").exists()
                && !dest.join("extension.vsixmanifest").exists()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// LSPDBG-24: archive modes are kept and an update replaces the old install.
    #[cfg(unix)]
    #[test]
    fn a_vsix_unpack_keeps_exec_bits_and_replaces_the_old_folder() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rs-vsix24-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vsix = dir.join("c.vsix");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&vsix).unwrap());
            let exec = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            let plain = zip::write::SimpleFileOptions::default().unix_permissions(0o644);
            z.start_file("extension/lldb/bin/lldb", exec).unwrap();
            z.write_all(b"x").unwrap();
            z.start_file("extension/readme.txt", plain).unwrap();
            z.write_all(b"y").unwrap();
            z.finish().unwrap();
        }
        let dest = dir.join("codelldb");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("stale"), "s").unwrap();
        assert_eq!(unpack_vsix(&vsix, &dest).unwrap(), 2);
        let mode = |p: &str| {
            std::fs::metadata(dest.join(p))
                .unwrap()
                .permissions()
                .mode()
                & 0o111
        };
        assert_ne!(mode("lldb/bin/lldb"), 0);
        assert_eq!(mode("readme.txt"), 0);
        assert!(!dest.join("stale").exists() && !dir.join("codelldb.old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
