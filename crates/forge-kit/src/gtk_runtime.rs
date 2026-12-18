//! The GTK 3 runtime for Windows, fetched and kept by Final Forge, never
//! installed: the gvsbuild release bundle (MSVC builds of GTK) is
//! downloaded, and what a program needs from it (the DLLs, the image
//! loaders, icons, themes and schemas, about 60 MB of the 300) goes to
//! `%LOCALAPPDATA%\FinalForge\gtk3-<version>`.  Programs built with GTK
//! find it there when run on this machine; installers copy it beside them.

use std::path::{Path, PathBuf};

/// Where fetched runtimes live.
pub fn base_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("FinalForge"))
}

/// The runtime a program would use now (`None`: none yet).
pub fn installed() -> Option<PathBuf> {
    ccl::widgetsets::gtk::runtime::fetched_runtimes()
        .into_iter()
        .next()
}

/// Whether a file of the release bundle belongs to the runtime.
pub fn wanted(name: &str) -> bool {
    if name.ends_with('/') || name.ends_with(".pdb") || name.ends_with(".lib") {
        return false;
    }
    const SKIP: [&str; 18] = [
        "mm-vc",
        "gtk-4",
        "gtk4",
        "gtksourceview",
        "girepository",
        "libssl",
        "libcrypto",
        "gettext",
        "rsvg-convert",
        "turbojpeg",
        "harfbuzz-subset",
        "harfbuzz-gpu",
        "harfbuzz-raster",
        "harfbuzz-vector",
        "cairo-script",
        "pkgconf",
        "textstyle",
        "graphene",
    ];
    let dll = name.starts_with("bin/")
        && name.ends_with(".dll")
        && !SKIP.iter().any(|s| name.contains(s))
        && !name.contains("sigc-")
        && !name.contains("glibmm");
    let tools = matches!(
        name,
        "bin/gdk-pixbuf-query-loaders.exe" | "bin/glib-compile-schemas.exe"
    );
    let data = [
        "lib/gdk-pixbuf-2.0/",
        "share/glib-2.0/schemas/",
        "share/icons/Adwaita/",
        "share/icons/hicolor/",
        "etc/gtk-3.0/",
        "share/themes/",
    ]
    .iter()
    .any(|p| name.starts_with(p));
    dll || tools || data
}

/// Extracts the runtime from the release bundle `zip` into `dest`
/// (made atomically: a half extraction is never taken for a runtime).
/// Returns the files written.
pub fn extract(zip: &Path, dest: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", zip.display()))?;
    let tmp = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut n = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        // Only plain relative paths (a bundle cannot write elsewhere).
        if !wanted(&name) || name.split('/').any(|p| p == ".." || p.contains(':')) {
            continue;
        }
        let out = tmp.join(&name);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // Streamed: the size an entry claims is not trusted for a buffer.
        let mut file =
            std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut file).map_err(|e| format!("{name}: {e}"))?;
        n += 1;
    }
    if !tmp.join("bin").is_dir() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("{} holds no GTK runtime", zip.display()));
    }
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(n)
}

/// The newest gvsbuild GTK 3 bundle: its version, download address and the
/// SHA-256 GitHub gives for it (lower-case hex; `None` when it gives none).
pub fn latest_release() -> Result<(String, String, Option<String>), String> {
    let body = crate::httpcompat::get_bytes(
        "https://api.github.com/repos/wingtk/gvsbuild/releases?per_page=10",
        &[("Accept", "application/vnd.github+json")],
        16 * 1024 * 1024,
        120,
    )?;
    let releases: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("GitHub's answer: {e}"))?;
    for rel in releases.as_array().into_iter().flatten() {
        for asset in rel
            .get("assets")
            .and_then(|a| a.as_array())
            .into_iter()
            .flatten()
        {
            let name = asset
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default();
            if name.starts_with("GTK3_Gvsbuild_")
                && name.ends_with("_x64.zip")
                && let Some(url) = asset.get("browser_download_url").and_then(|u| u.as_str())
            {
                let version = name
                    .trim_start_matches("GTK3_Gvsbuild_")
                    .trim_end_matches("_x64.zip")
                    .to_string();
                let digest = asset
                    .get("digest")
                    .and_then(|d| d.as_str())
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(|h| h.to_ascii_lowercase());
                return Ok((version, url.to_string(), digest));
            }
        }
    }
    Err("no GTK 3 bundle among gvsbuild's recent releases".into())
}

/// SHA-256 of a file (lower-case hex), streamed.
fn file_sha256(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Fetches the newest runtime (unless one is there): `report` hears what
/// happens.  Runs a while: call it on a worker thread.
pub fn fetch(report: &dyn Fn(String)) -> Result<PathBuf, String> {
    if let Some(r) = installed() {
        return Ok(r);
    }
    let base = base_dir().ok_or("LOCALAPPDATA is not set")?;
    report("Looking for the newest GTK 3 runtime (gvsbuild)...".into());
    let (version, url, digest) = latest_release()?;
    let want = digest.ok_or_else(|| format!("GitHub publishes no SHA-256 for GTK {version}: it cannot be checked, so it was not downloaded"))?;
    let downloads = base.join("downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    let zip = downloads.join(format!("GTK3_Gvsbuild_{version}_x64.zip"));
    // A cached bundle is reused only when it is the one GitHub published.
    if zip.is_file() && file_sha256(&zip).ok().as_deref() != Some(want.as_str()) {
        let _ = std::fs::remove_file(&zip);
    }
    if !zip.is_file() {
        report(format!("Downloading GTK {version} (about 300 MB)..."));
        let partial = zip.with_extension("part");
        if let Err(e) = crate::httpcompat::download(&url, &partial, 1 << 30, 1800) {
            let _ = std::fs::remove_file(&partial);
            return Err(format!("the download of {url} failed: {e}"));
        }
        report("Checking its SHA-256...".into());
        let got = file_sha256(&partial);
        if got.as_deref().ok() != Some(want.as_str()) {
            let _ = std::fs::remove_file(&partial);
            return Err(format!(
                "the download's SHA-256 is {}, not the {want} GitHub publishes: it was not installed",
                got.unwrap_or_else(|e| e)
            ));
        }
        std::fs::rename(&partial, &zip).map_err(|e| e.to_string())?;
    }
    report(format!("Extracting the runtime of GTK {version}..."));
    let dest = base.join(format!("gtk3-{version}"));
    let n = extract(&zip, &dest)?;
    let _ = std::fs::remove_file(&zip); // KIT-21: the ~300 MB bundle is not needed once extracted
    report(format!("GTK {version}: {n} files in {}.", dest.display()));
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_is_the_dlls_and_their_data() {
        for keep in [
            "bin/gtk-3-vs17.dll",
            "bin/cairo-2.dll",
            "lib/gdk-pixbuf-2.0/2.10.0/loaders.cache",
            "share/icons/Adwaita/index.theme",
            "share/glib-2.0/schemas/gschemas.compiled",
        ] {
            assert!(wanted(keep), "{keep}");
        }
        for drop in [
            "bin/gtk-4-1.dll",
            "bin/gtk-3-vs17.pdb",
            "bin/gtkmm-vc143-3.0-1.dll",
            "lib/gtk-3.0.lib",
            "include/gtk-3.0/gtk/gtk.h",
            "share/locale/de/LC_MESSAGES/gtk30.mo",
            "bin/libcrypto-3-x64.dll",
        ] {
            assert!(!wanted(drop), "{drop}");
        }
    }
}

/// Extracts the downloaded bundle into a scratch folder (needs the
/// download; `cargo test --lib extract_the_bundle -- --ignored`).
#[cfg(test)]
#[test]
#[ignore = "external"]
fn extract_the_bundle() {
    let zip = std::fs::read_dir(base_dir().unwrap().join("downloads"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "zip"))
        .expect("a downloaded bundle");
    let dest = std::env::temp_dir()
        .join(format!("ccl-gtk-extract-{}", std::process::id()))
        .join("gtk3-test");
    let n = extract(&zip, &dest).unwrap();
    assert!(
        n > 500
            && dest.join("bin/gtk-3-vs17.dll").is_file()
            && dest.join("share/icons/Adwaita").is_dir(),
        "{n}"
    );
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}
