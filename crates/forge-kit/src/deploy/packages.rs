//! Packages Final Forge writes itself, without the system's tools: the
//! portable `.zip`, and the `.deb`, `.rpm` and Alpine `.apk` when
//! `dpkg-deb`, `rpmbuild` or Alpine's tools are not there (from the same
//! tree the tools would package).

use std::io::Write;
use std::path::{Path, PathBuf};

use super::generate::{self, Content, TreeEntry};
use super::payload::PayloadFile;
use super::settings::Resolved;

/// A file of an archive: its path, its bytes, its mode.
pub type Entry = (String, Vec<u8>, u32);

/// The tree's entries with their bytes (`program`: the Linux build), by path: the same files make
/// the same package.
pub fn materialize(tree: &[TreeEntry], program: &Path) -> Result<Vec<Entry>, String> {
    let mut entries =
        tree.iter()
            .map(|e| {
                let data = match &e.content {
                    Content::Bytes(b) => b.clone(),
                    Content::File(p) => {
                        std::fs::read(p).map_err(|err| format!("{}: {err}", p.display()))?
                    }
                    Content::Program => std::fs::read(program)
                        .map_err(|err| format!("{}: {err}", program.display()))?,
                };
                Ok((e.path.clone(), data, e.mode))
            })
            .collect::<Result<Vec<Entry>, String>>()?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// The time a package is told to carry (`SOURCE_DATE_EPOCH`, reproducible builds).
fn source_date() -> Option<u64> {
    crate::workflow::child_env_var("SOURCE_DATE_EPOCH")?
        .trim()
        .parse()
        .ok()
}

/// The time written into a package: [`source_date`], else now.
fn now() -> u64 {
    source_date().unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    })
}

/// The parent folders of `entries` (each once, parents first).
fn folders(entries: &[Entry]) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    for (path, _, _) in entries {
        let parts: Vec<&str> = path.split('/').collect();
        for n in 1..parts.len() {
            let d = parts[..n].join("/");
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    dirs
}

/// A tar of `entries` (paths prefixed with `prefix`, `./` for Debian),
/// the folders included, owned by root.
fn tar(entries: &[Entry], prefix: &str, end: bool) -> Result<Vec<u8>, String> {
    tar_with(entries, prefix, end, false)
}

/// [`tar`], each file preceded by a PAX header with its SHA-1 when
/// `apk_checksums` (Alpine's apk 3 refuses files without one).
fn tar_with(
    entries: &[Entry],
    prefix: &str,
    end: bool,
    apk_checksums: bool,
) -> Result<Vec<u8>, String> {
    let mut tar = tar::Builder::new(Vec::new());
    let mtime = now();
    let header = |mode: u32, size: u64, kind: tar::EntryType| {
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(kind);
        h.set_mode(mode);
        h.set_size(size);
        h.set_mtime(mtime);
        h.set_uid(0);
        h.set_gid(0);
        let _ = h.set_username("root");
        let _ = h.set_groupname("root");
        h
    };
    for d in folders(entries) {
        let mut h = header(0o755, 0, tar::EntryType::Directory);
        tar.append_data(&mut h, format!("{prefix}{d}/"), std::io::empty())
            .map_err(|e| e.to_string())?;
    }
    for (path, data, mode) in entries {
        if apk_checksums {
            use sha1::Digest;
            let hex: String = sha1::Sha1::digest(data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            // A PAX record is "<length> <key>=<value>\n", the length counting itself.
            let body = format!(" APK-TOOLS.checksum.SHA1={hex}\n");
            let mut n = body.len() + 2;
            while format!("{n}{body}").len() != n {
                n += 1;
            }
            let record = format!("{n}{body}");
            let mut x = header(0o644, record.len() as u64, tar::EntryType::XHeader);
            tar.append_data(&mut x, "PaxHeader", record.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        let mut h = header(*mode, data.len() as u64, tar::EntryType::Regular);
        tar.append_data(&mut h, format!("{prefix}{path}"), data.as_slice())
            .map_err(|e| e.to_string())?;
    }
    if end {
        tar.into_inner().map_err(|e| e.to_string())
    } else {
        // tar::Builder always ends the archive: cut its two zero blocks.
        let mut v = tar.into_inner().map_err(|e| e.to_string())?;
        while v.len() >= 512 && v[v.len() - 512..].iter().all(|b| *b == 0) {
            v.truncate(v.len() - 512);
        }
        Ok(v)
    }
}

fn gzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(data).map_err(|e| e.to_string())?;
    gz.finish().map_err(|e| e.to_string())
}

/// One member of an `ar` archive.
fn ar_member(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let header = format!(
        "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
        name,
        now(),
        0,
        0,
        "100644",
        data.len()
    );
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(b'\n');
    }
}

/// The Debian package: `ar` of `debian-binary`, `control.tar.gz` and
/// `data.tar.gz`.
pub fn write_deb(r: &Resolved, entries: &[Entry], path: &Path) -> Result<PathBuf, String> {
    let size_kb = entries
        .iter()
        .map(|(_, d, _)| d.len() as u64)
        .sum::<u64>()
        .div_ceil(1024);
    let control = generate::deb_control(r, size_kb);
    let md5sums: String = entries
        .iter()
        .map(|(p, d, _)| format!("{:x}  {p}\n", md5(d)))
        .collect();
    let post = generate::deb_postinst();
    let control_tar = gzip(&tar(
        &[
            ("control".into(), control.into_bytes(), 0o644),
            ("md5sums".into(), md5sums.into_bytes(), 0o644),
            ("postinst".into(), post.clone().into_bytes(), 0o755),
            ("postrm".into(), post.into_bytes(), 0o755),
        ],
        "./",
        true,
    )?)?;
    let data_tar = gzip(&tar(entries, "./", true)?)?;
    let mut deb = b"!<arch>\n".to_vec();
    ar_member(&mut deb, "debian-binary", b"2.0\n");
    ar_member(&mut deb, "control.tar.gz", &control_tar);
    ar_member(&mut deb, "data.tar.gz", &data_tar);
    std::fs::write(path, deb).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// The RPM package (the `rpm` crate).
pub fn write_rpm(r: &Resolved, entries: &[Entry], path: &Path) -> Result<PathBuf, String> {
    let version = generate::rpm_version(&r.version);
    let mut b = rpm::PackageBuilder::new(
        &r.package,
        &version,
        &r.license,
        r.s.architecture.rpm(),
        &generate::summary(r),
    );
    let config = rpm::BuildConfig::v4().compression(rpm::CompressionType::Gzip);
    b.using_config(match source_date().and_then(|t| u32::try_from(t).ok()) {
        Some(t) => config.source_date(t),
        None => config,
    });
    b.description(r.description.clone());
    b.vendor(r.publisher.clone());
    b.packager(r.maintainer.clone());
    b.release("1");
    if !r.website.is_empty() {
        b.url(r.website.clone());
    }
    for (p, data, mode) in entries {
        b.with_file_contents(
            data.clone(),
            rpm::FileOptions::new(format!("/{p}")).permissions(*mode as u16),
        )
        .map_err(|e| e.to_string())?;
    }
    for d in &r.rpm_depends {
        b.requires(rpm::Dependency::any(d.as_str()));
    }
    let pkg = b.build().map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    pkg.write(&mut f).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())?;
    Ok(path.to_path_buf())
}

/// An Alpine package (apk v2, unsigned: `apk add --allow-untrusted`):
/// the gzipped `.PKGINFO` tar segment, then the gzipped data tar.
pub fn write_apk(r: &Resolved, entries: &[Entry], path: &Path) -> Result<PathBuf, String> {
    use sha2::Digest;
    let data = gzip(&tar_with(entries, "", true, true)?)?;
    let hash: String = sha2::Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let size: u64 = entries.iter().map(|(_, d, _)| d.len() as u64).sum();
    let info = generate::pkginfo(r, size, &hash, now());
    let control = gzip(&tar(
        &[(".PKGINFO".into(), info.into_bytes(), 0o644)],
        "",
        false,
    )?)?;
    let mut out = control;
    out.extend_from_slice(&data);
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// The portable `.zip`: a folder named after the program with the
/// program, its files, the license and the GTK runtime.
pub fn write_zip(
    r: &Resolved,
    exe: &Path,
    files: &[PayloadFile],
    license: Option<&Path>,
    gtk: Option<&Path>,
    path: &Path,
) -> Result<PathBuf, String> {
    use zip::write::SimpleFileOptions;
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut z = zip::ZipWriter::new(f);
    let top = r
        .app_name
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "");
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let add = |z: &mut zip::ZipWriter<std::fs::File>,
               name: String,
               src: &Path,
               mode: u32|
     -> Result<(), String> {
        let data = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
        z.start_file(format!("{top}/{name}"), opts.unix_permissions(mode))
            .map_err(|e| e.to_string())?;
        z.write_all(&data).map_err(|e| e.to_string())
    };
    let exe_name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    add(&mut z, exe_name, exe, 0o755)?;
    for pf in files {
        add(&mut z, pf.dest.clone(), &pf.source, 0o644)?;
    }
    if let Some(l) = license {
        add(
            &mut z,
            l.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "LICENSE".into()),
            l,
            0o644,
        )?;
    }
    if let Some(g) = gtk {
        let mut all = Vec::new();
        collect(g, "", &mut all);
        for rel in all {
            add(&mut z, format!("gtk/{rel}"), &g.join(&rel), 0o644)?;
        }
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(path.to_path_buf())
}

fn collect(root: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }) else {
        return;
    };
    let mut found: Vec<_> = rd.flatten().collect();
    found.sort_by_key(|e| e.file_name());
    for e in found {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            collect(root, &p, out);
        } else {
            out.push(p);
        }
    }
}

/// MD5 (the `md5sums` of a Debian package).
pub fn md5(data: &[u8]) -> u128 {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let (mut a0, mut b0, mut c0, mut d0) = (
        0x6745_2301u32,
        0xefcd_ab89u32,
        0x98ba_dcfeu32,
        0x1032_5476u32,
    );
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk
            .chunks(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let bytes: Vec<u8> = [a0, b0, c0, d0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    u128::from_be_bytes(bytes.try_into().unwrap_or([0; 16]))
}

#[cfg(test)]
mod tests {
    use super::super::settings::{ExtraFiles, InstallerSettings, ProjectInfo, resolve};
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kit_packages_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn packing_twice_gives_the_same_bytes() {
        let dir = scratch("twice");
        for f in ["app", "a.txt", "b.txt"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        let project = ProjectInfo {
            dir: dir.clone(),
            language: "rust".into(),
            name: "app".into(),
            version: "1.2.3".into(),
            description: "An app.".into(),
            authors: vec!["Ada <ada@example.com>".into()],
            license: "MIT".into(),
            homepage: String::new(),
            uses_ccl: false,
            gtk_on_windows: false,
        };
        let rule = |source: &str| ExtraFiles {
            source: source.into(),
            dest: String::new(),
        };
        const EPOCH: u64 = 1_700_000_000;
        crate::workflow::set_child_env("SOURCE_DATE_EPOCH", Some(EPOCH.to_string()));
        let pack = |rules: [&str; 2]| -> Vec<(&str, Vec<u8>)> {
            let settings = InstallerSettings {
                files: rules.map(rule).to_vec(),
                ..Default::default()
            };
            let r = resolve(&project, &settings);
            let files = super::super::payload::extra_files(&dir, &settings.files).unwrap();
            let tree = generate::linux_tree(&r, &dir, &files, generate::Family::Debian);
            let entries = materialize(&tree, &dir.join("app")).unwrap();
            type Writer = fn(&Resolved, &[Entry], &Path) -> Result<PathBuf, String>;
            let writers: [(&str, Writer); 3] =
                [("deb", write_deb), ("rpm", write_rpm), ("apk", write_apk)];
            writers
                .into_iter()
                .map(|(kind, write)| {
                    let out = write(&r, &entries, &dir.join(format!("out.{kind}"))).unwrap();
                    (kind, std::fs::read(out).unwrap())
                })
                .collect()
        };
        let first = pack(["a.txt", "b.txt"]);
        // Another second, and the files named in another order.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let second = pack(["b.txt", "a.txt"]);
        for ((kind, a), (_, b)) in first.iter().zip(&second) {
            assert!(a == b, "the {kind} differs");
        }
        let deb = &first[0].1;
        assert_eq!(
            std::str::from_utf8(&deb[24..36]).unwrap().trim(),
            EPOCH.to_string()
        );
        crate::workflow::set_child_env("SOURCE_DATE_EPOCH", Some("tomorrow".into()));
        assert!(now() > EPOCH, "a value that is no time is ignored");
        crate::workflow::set_child_env("SOURCE_DATE_EPOCH", None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_files_of_a_folder_come_in_one_order() {
        let dir = scratch("order");
        std::fs::create_dir_all(dir.join("m")).unwrap();
        for f in ["z", "b", "m/y", "m/c", "a", "k", "q"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        let mut all = Vec::new();
        collect(&dir, "", &mut all);
        assert_eq!(all, ["a", "b", "k", "m/c", "m/y", "q", "z"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
