//! Go on Windows: what is special about linking CCL with cgo there.
//!
//! cgo needs a GNU-style C compiler (MinGW-w64 `gcc`, `clang` of llvm-mingw, or `zig cc`); the
//! MSVC compiler `cl.exe` cannot be used.  Final Forge builds CCL with the MSVC toolchain, and
//! GNU `ld` cannot read an MSVC static library (`/defaultlib:msvcrt` directives, a second copy
//! of the compiler's helper routines).  It can link a DLL, so Go programs use `ccl.dll`
//! (the crate is also a `cdylib`): `CGO_LDFLAGS=-L<dll folder>` and the binding's
//! `#cgo windows LDFLAGS: -lccl` name it once, and the DLL is copied beside the program.
//!
//! This module has the parts that do not depend on the machine they run on, so they are
//! tested everywhere: a reader of a DLL's export table, the order in which C compilers are
//! looked for, and the explanation shown when there is none.

use std::path::{Path, PathBuf};

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The names a PE file (a DLL) exports, sorted; no tool is needed to read them.
pub fn pe_exports(b: &[u8]) -> Result<Vec<String>, String> {
    let bad = || "not a valid PE file (DLL)".to_string();
    if b.get(..2) != Some(b"MZ") {
        return Err(bad());
    }
    let pe = u32_at(b, 0x3c).ok_or_else(bad)?;
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err(bad());
    }
    let sections = u16_at(b, pe + 6).ok_or_else(bad)?;
    let opt_size = u16_at(b, pe + 20).ok_or_else(bad)?;
    let opt = pe + 24;
    let dir = match u16_at(b, opt).ok_or_else(bad)? {
        0x20b => opt + 112,
        0x10b => opt + 96,
        _ => return Err(bad()),
    };
    let export_rva = u32_at(b, dir).ok_or_else(bad)?;
    if export_rva == 0 {
        return Ok(Vec::new());
    }
    let table = opt + opt_size;
    // RVA -> file offset
    let offset = |rva: usize| -> Option<usize> {
        (0..sections).find_map(|i| {
            let s = table + i * 40;
            let (vsize, va, raw_size, raw) = (
                u32_at(b, s + 8)?,
                u32_at(b, s + 12)?,
                u32_at(b, s + 16)?,
                u32_at(b, s + 20)?,
            );
            (rva >= va && rva < va + vsize.max(raw_size)).then(|| raw + rva - va)
        })
    };
    let exp = offset(export_rva).ok_or_else(bad)?;
    let count = u32_at(b, exp + 24).ok_or_else(bad)?;
    let names = offset(u32_at(b, exp + 32).ok_or_else(bad)?).ok_or_else(bad)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = offset(u32_at(b, names + i * 4).ok_or_else(bad)?).ok_or_else(bad)?;
        let end = b
            .get(at..)
            .and_then(|t| t.iter().position(|&c| c == 0))
            .ok_or_else(bad)?;
        out.push(String::from_utf8_lossy(&b[at..at + end]).to_string());
    }
    out.sort();
    Ok(out)
}

/// MinGW's gcc under the names it goes by, in the order they are preferred.
const GCC_NAMES: &[&str] = &["gcc.exe", "x86_64-w64-mingw32-gcc.exe"];

/// The first MinGW-style `gcc` of the folders on the `PATH`, then the usual `places` (Nim's
/// `dist\mingw64`, w64devkit, MSYS2, scoop, WinLibs...), then a llvm-mingw `clang`;
/// `exists` says whether a file is there.  `None`: there is none (Zig is the caller's last resort).
pub fn pick_gcc(
    path: &[PathBuf],
    places: &[PathBuf],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let look = |dirs: &[PathBuf], names: &[&str]| {
        dirs.iter()
            .find_map(|d| names.iter().map(|n| d.join(n)).find(|p| exists(p)))
    };
    look(path, GCC_NAMES)
        .or_else(|| look(places, GCC_NAMES))
        .or_else(|| {
            // llvm-mingw's clang targets MinGW; Visual Studio's and LLVM's own clang target MSVC and are not taken.
            let mingw_dirs: Vec<PathBuf> = path
                .iter()
                .chain(places)
                .filter(|d| d.to_string_lossy().to_ascii_lowercase().contains("mingw"))
                .cloned()
                .collect();
            look(&mingw_dirs, &["x86_64-w64-mingw32-clang.exe", "clang.exe"])
        })
}

/// The usual folders of a MinGW-w64 toolchain on Windows beyond the ones Go's own search names:
/// Nim's bundled one (beside the `nim` found), w64devkit, MSYS2 and scoop.
pub fn usual_places(nim: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = super::nim_cc::candidate_dirs(nim, None, super::install::Platform::Windows);
    for d in [
        "C:/msys64/clang64/bin",
        "C:/llvm-mingw/bin",
        "C:/mingw32/bin",
        "C:/TDM-GCC-64/bin",
    ] {
        dirs.push(PathBuf::from(d));
    }
    if let Some(h) = home {
        // w64devkit and llvm-mingw unpacked in the home folder, scoop's, and Nim by choosenim.
        for sub in [
            "w64devkit/bin",
            "llvm-mingw/bin",
            "scoop/apps/w64devkit/current/bin",
            "scoop/apps/llvm-mingw/current/bin",
            "scoop/apps/mingw/current/bin",
            "scoop/apps/gcc/current/bin",
        ] {
            dirs.push(h.join(sub));
        }
        if let Ok(rd) = std::fs::read_dir(h.join(".choosenim").join("toolchains")) {
            for e in rd.flatten() {
                dirs.push(e.path().join("dist").join("mingw64").join("bin"));
            }
        }
    }
    dirs
}

/// What to say when cgo has no usable C compiler: why `cl.exe` does not do, and what to install.
/// `msvc_only`: `cl.exe` was found but no GNU compiler.
pub fn no_compiler_help(msvc_only: bool) -> String {
    let mut s = String::from("cgo needs a GNU-style C compiler and none was found.");
    if msvc_only {
        s.push_str(" Visual Studio's cl.exe is on this computer, but cgo cannot use it (it speaks GCC's command line).");
    }
    s.push_str(
        " Install one of these and restart Final Forge: w64devkit (https://github.com/skeeto/w64devkit, unzip it anywhere and put its bin folder on the PATH), \
         MSYS2 (pacman -S mingw-w64-ucrt-x86_64-gcc), WinLibs (winget install BrechtSanders.WinLibs.POSIX.UCRT) or scoop install mingw. \
         The MinGW that comes with Nim (<nim>\\dist\\mingw64\\bin) is found by itself, and so is Zig (zig cc) as a last resort. \
         Or set CC in Tools > Options > Languages > Go. Go programs that use CCL link the CCL DLL (ccl.dll), which any of these can use.",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal PE32+ DLL exporting `names`.
    fn dll(names: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86..0x88].copy_from_slice(&1u16.to_le_bytes()); // one section
        b[0x94..0x96].copy_from_slice(&240u16.to_le_bytes()); // optional header size
        let opt = 0x98;
        b[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        // export directory at RVA 0x1000 (file offset 0x200): section VA 0x1000 -> raw 0x200
        b[opt + 112..opt + 116].copy_from_slice(&0x1000u32.to_le_bytes());
        let sec = opt + 240;
        b[sec + 8..sec + 12].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        let exp = 0x200;
        b[exp + 24..exp + 28].copy_from_slice(&(names.len() as u32).to_le_bytes());
        b[exp + 32..exp + 36].copy_from_slice(&0x1040u32.to_le_bytes()); // names array at offset 0x240
        let mut text = 0x1080u32;
        for (i, n) in names.iter().enumerate() {
            b[0x240 + i * 4..0x244 + i * 4].copy_from_slice(&text.to_le_bytes());
            let at = (text - 0x1000 + 0x200) as usize;
            b[at..at + n.len()].copy_from_slice(n.as_bytes());
            text += n.len() as u32 + 1;
        }
        b
    }

    #[test]
    fn the_export_table_of_a_dll_is_read() {
        assert_eq!(
            pe_exports(&dll(&["ccl_run", "ccl_app_new", "ccl_a"])).unwrap(),
            ["ccl_a", "ccl_app_new", "ccl_run"]
        );
        assert_eq!(pe_exports(&dll(&[])).unwrap(), Vec::<String>::new());
        assert!(
            pe_exports(b"MZ").is_err()
                && pe_exports(b"\x7fELF....").is_err()
                && pe_exports(&[]).is_err()
        );
        let mut cut = dll(&["ccl_x"]);
        cut.truncate(0x244);
        assert!(
            pe_exports(&cut).is_err(),
            "a cut-off file is an error, not a panic"
        );
    }

    fn has(files: &'static [&'static str]) -> impl Fn(&Path) -> bool {
        move |p: &Path| files.iter().any(|f| Path::new(f) == p)
    }

    #[test]
    fn compilers_are_looked_for_in_order() {
        let path = vec![PathBuf::from("/p/bin")];
        let places = vec![
            PathBuf::from("/nim/dist/mingw64/bin"),
            PathBuf::from("/w64devkit/bin"),
        ];
        // the PATH wins over the usual places
        assert_eq!(
            pick_gcc(
                &path,
                &places,
                &has(&["/p/bin/gcc.exe", "/nim/dist/mingw64/bin/gcc.exe"])
            ),
            Some(PathBuf::from("/p/bin/gcc.exe"))
        );
        // Nim's MinGW before w64devkit (the order of `places`)
        assert_eq!(
            pick_gcc(
                &path,
                &places,
                &has(&["/w64devkit/bin/gcc.exe", "/nim/dist/mingw64/bin/gcc.exe"])
            ),
            Some(PathBuf::from("/nim/dist/mingw64/bin/gcc.exe"))
        );
        // the prefixed name is also gcc
        assert_eq!(
            pick_gcc(
                &path,
                &places,
                &has(&["/w64devkit/bin/x86_64-w64-mingw32-gcc.exe"])
            ),
            Some(PathBuf::from("/w64devkit/bin/x86_64-w64-mingw32-gcc.exe"))
        );
        // clang only from a MinGW toolchain
        let llvm = vec![PathBuf::from("/llvm-mingw/bin"), PathBuf::from("/LLVM/bin")];
        assert_eq!(
            pick_gcc(&[], &llvm, &has(&["/llvm-mingw/bin/clang.exe"])),
            Some(PathBuf::from("/llvm-mingw/bin/clang.exe"))
        );
        assert_eq!(
            pick_gcc(&[], &llvm, &has(&["/LLVM/bin/clang.exe"])),
            None,
            "MSVC-targeting clang is not taken"
        );
        assert_eq!(pick_gcc(&path, &places, &has(&[])), None);
    }

    #[test]
    fn usual_places_include_nims_mingw() {
        let p = usual_places(
            Some(Path::new("C:/Apps/nim/bin/nim.exe")),
            Some(Path::new("C:/Users/u")),
        );
        assert!(
            p.contains(&PathBuf::from("C:/Apps/nim/dist/mingw64/bin")),
            "{p:?}"
        );
        assert!(
            p.contains(&PathBuf::from("C:/w64devkit/bin"))
                && p.contains(&PathBuf::from("C:/Users/u/scoop/apps/mingw/current/bin")),
            "{p:?}"
        );
    }

    #[test]
    fn the_help_explains_the_choice() {
        let h = no_compiler_help(true);
        assert!(
            h.contains("cl.exe")
                && h.contains("cannot use it")
                && h.contains("w64devkit")
                && h.contains("dist\\mingw64"),
            "{h}"
        );
        assert!(!no_compiler_help(false).contains("Visual Studio's cl.exe"));
    }
}
