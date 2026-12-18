//! Finding debug adapters: lldb-dap (LLVM), CodeLLDB (the VS Code
//! extension's adapter, used as it is installed) and GDB's own DAP
//! interpreter (`gdb -i dap`, GDB 14 and later).  None is linked into the
//! IDE; each is an external program, found on `PATH`, in the usual
//! install folders, or where Tools > Options > Debugger says.

use std::path::{Path, PathBuf};

use crate::lang::{find_on_path, home_dir, program_version};

/// A kind of debug adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdapterKind {
    /// LLVM's `lldb-dap` (once `lldb-vscode`).
    LldbDap,
    /// CodeLLDB's `codelldb` (with Rust formatters built in).
    CodeLldb,
    /// `gdb -i dap`.
    Gdb,
    /// Craw's `craw dap` (it runs the program in the Craw interpreter).
    CrawDap,
    /// Go's Delve, `dlv dap` (a DAP server on a TCP port).
    DelveDap,
    /// Python's environment-local debugpy adapter.
    Debugpy,
}

impl AdapterKind {
    pub const ALL: [AdapterKind; 6] = [
        AdapterKind::CodeLldb,
        AdapterKind::LldbDap,
        AdapterKind::Gdb,
        AdapterKind::CrawDap,
        AdapterKind::DelveDap,
        AdapterKind::Debugpy,
    ];

    /// Adapters whose executable location is independent of the open project.
    pub fn configurable() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|kind| *kind != Self::Debugpy)
    }

    /// Its key in settings (`debug.adapter.<id>`).
    pub fn id(self) -> &'static str {
        match self {
            AdapterKind::LldbDap => "lldb-dap",
            AdapterKind::CodeLldb => "codelldb",
            AdapterKind::Gdb => "gdb",
            AdapterKind::CrawDap => "craw-dap",
            AdapterKind::DelveDap => "dlv",
            AdapterKind::Debugpy => "debugpy",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            AdapterKind::LldbDap => "lldb-dap",
            AdapterKind::CodeLldb => "CodeLLDB",
            AdapterKind::Gdb => "GDB",
            AdapterKind::CrawDap => "craw dap",
            AdapterKind::DelveDap => "Delve (dlv)",
            AdapterKind::Debugpy => "debugpy",
        }
    }
    pub fn by_id(id: &str) -> Option<AdapterKind> {
        AdapterKind::ALL.into_iter().find(|k| k.id() == id)
    }
    /// The arguments that make a TCP adapter listen on `port` (CodeLLDB:
    /// `--port N`; Delve: `--listen=127.0.0.1:N`); `None`: it speaks DAP on stdio.
    pub fn listen_args(self, port: u16) -> Option<Vec<String>> {
        match self {
            AdapterKind::CodeLldb => Some(vec!["--port".into(), port.to_string()]),
            AdapterKind::DelveDap => Some(vec![format!("--listen=127.0.0.1:{port}")]),
            _ => None,
        }
    }
    /// The `adapterID` sent in `initialize`.
    pub fn adapter_id(self) -> &'static str {
        match self {
            AdapterKind::LldbDap => "lldb-dap",
            AdapterKind::CodeLldb => "lldb",
            AdapterKind::Gdb => "gdb",
            AdapterKind::CrawDap => "craw",
            AdapterKind::DelveDap => "go",
            AdapterKind::Debugpy => "python",
        }
    }
    /// How to get it, for this platform.
    pub fn install_hint(self) -> &'static str {
        match (self, cfg!(windows)) {
            (AdapterKind::CodeLldb, _) => {
                "CodeLLDB: install the \"CodeLLDB\" extension (vadimcn.vscode-lldb) in VS Code, or download its .vsix from github.com/vadimcn/codelldb/releases and unzip it; Final Forge finds its adapter\\codelldb in the VS Code extensions folder; Debug > Download Debug Adapter fetches it for you."
            }
            (AdapterKind::LldbDap, true) => {
                "lldb-dap: install LLVM (winget install LLVM.LLVM, or the installer from github.com/llvm/llvm-project/releases); it puts lldb-dap.exe in C:\\Program Files\\LLVM\\bin."
            }
            (AdapterKind::LldbDap, false) => {
                "lldb-dap: install LLDB (Arch: pacman -S lldb; Debian/Ubuntu: apt install lldb, which names it lldb-dap-<version>; Fedora: dnf install lldb)."
            }
            (AdapterKind::Gdb, true) => {
                "GDB 14 or later with Python (MSYS2: pacman -S mingw-w64-ucrt-x86_64-gdb); it suits programs built for the GNU target."
            }
            (AdapterKind::CrawDap, _) => {
                "craw dap: part of the Craw tools (craw; cargo install --git https://github.com/raviteja-bhupatiraju/Craw); the Windows installer bundles it in the craw folder beside Final Forge."
            }
            (AdapterKind::Debugpy, _) => "Install debugpy in the active Python environment.",
            (AdapterKind::DelveDap, _) => {
                "Delve: go install github.com/go-delve/delve/cmd/dlv@latest (it goes to GOPATH/bin, usually ~/go/bin)."
            }
            (AdapterKind::Gdb, false) => {
                "GDB 14 or later (Arch: pacman -S gdb; Debian/Ubuntu: apt install gdb)."
            }
        }
    }
}

/// An adapter found: the program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub kind: AdapterKind,
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Adapter {
    pub fn describe(&self) -> String {
        format!("{} ({})", self.kind.name(), self.program.display())
    }
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// A version in a folder name (`vadimcn.vscode-lldb-1.12.2` → [1, 12, 2]).
fn version_of(name: &str) -> Vec<u32> {
    let tail = name.rsplit('-').next().unwrap_or_default();
    tail.split('.').map_while(|p| p.parse().ok()).collect()
}

/// The folders VS Code and its relatives keep extensions in.
fn extension_dirs() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    [
        ".vscode",
        ".vscode-insiders",
        ".vscode-oss",
        ".vscode-server",
        ".cursor",
        ".windsurf",
        ".vscodium",
    ]
    .iter()
    .map(|d| home.join(d).join("extensions"))
    .collect()
}

/// CodeLLDB's adapter in the newest `vadimcn.vscode-lldb-*` extension.
pub fn find_codelldb_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut found: Vec<(Vec<u32>, PathBuf)> = Vec::new();
    for d in dirs {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("vadimcn.vscode-lldb") {
                continue;
            }
            let p = e.path().join("adapter").join(exe("codelldb"));
            if p.is_file() {
                found.push((version_of(&name), p));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.pop().map(|(_, p)| p)
}

/// lldb-dap in the usual places.
fn find_lldb_dap() -> Option<PathBuf> {
    for name in ["lldb-dap", "lldb-vscode"] {
        if let Some(p) = find_on_path(name) {
            return Some(p);
        }
    }
    if cfg!(windows) {
        let mut dirs = Vec::new();
        for var in ["ProgramFiles", "ProgramW6432"] {
            if let Some(pf) = std::env::var_os(var) {
                dirs.push(PathBuf::from(pf).join("LLVM").join("bin"));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("LLVM")
                    .join("bin"),
            );
        }
        return dirs
            .into_iter()
            .map(|d| d.join("lldb-dap.exe"))
            .find(|p| p.is_file());
    }
    // Debian and Ubuntu name it by version; so do the LLVM folders.
    for v in (14..=30).rev() {
        if let Some(p) = find_on_path(&format!("lldb-dap-{v}"))
            .or_else(|| find_on_path(&format!("lldb-vscode-{v}")))
        {
            return Some(p);
        }
        let p = PathBuf::from(format!("/usr/lib/llvm-{v}/bin/lldb-dap"));
        if p.is_file() {
            return Some(p);
        }
    }
    [
        "/usr/local/opt/llvm/bin/lldb-dap",
        "/opt/homebrew/opt/llvm/bin/lldb-dap",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

/// GDB's major version from `gdb --version` (`GNU gdb (GDB) 18.1`).
pub fn gdb_major(version_line: &str) -> Option<u32> {
    version_line.split_whitespace().rev().find_map(|w| {
        w.split('.')
            .next()
            .and_then(|m| m.parse().ok())
            .filter(|_| w.contains('.'))
    })
}

/// GDB, when it speaks DAP (14 or later).
fn find_gdb(configured: &str) -> Option<PathBuf> {
    let p = if configured.trim().is_empty() {
        find_on_path("gdb").or_else(|| {
            if cfg!(windows) {
                [
                    "C:\\msys64\\ucrt64\\bin\\gdb.exe",
                    "C:\\msys64\\mingw64\\bin\\gdb.exe",
                    "C:\\msys64\\clang64\\bin\\gdb.exe",
                ]
                .iter()
                .map(PathBuf::from)
                .find(|p| p.is_file())
            } else {
                None
            }
        })?
    } else {
        find_on_path(configured.trim())?
    };
    let v = program_version(&p, &["--version"])?;
    gdb_major(&v).filter(|m| *m >= 14).map(|_| p)
}

/// Adapter `kind`: `configured` (Tools > Options > Debugger) when set,
/// else where it is usually installed.
pub fn find(kind: AdapterKind, configured: &str) -> Option<Adapter> {
    let configured = configured.trim();
    let program = match kind {
        AdapterKind::Gdb => find_gdb(configured)?,
        AdapterKind::CrawDap => {
            if configured.is_empty() {
                crate::lang::all()
                    .iter()
                    .filter_map(|l| l.debug())
                    .find_map(|d| d.locate_adapter(kind, ""))?
            } else {
                find_on_path(configured)?
            }
        }
        AdapterKind::Debugpy => return None, // Resolved by the Python project at launch.
        AdapterKind::DelveDap => crate::lang::all()
            .iter()
            .filter_map(|l| l.debug())
            .find_map(|d| d.locate_adapter(kind, configured))?,
        _ if !configured.is_empty() => find_on_path(configured)?,
        AdapterKind::LldbDap => find_lldb_dap()?,
        AdapterKind::CodeLldb => find_on_path("codelldb")
            .or_else(|| find_codelldb_in(&extension_dirs()))
            .or_else(super::install::installed_codelldb)?,
    };
    let args = match kind {
        AdapterKind::Gdb => vec!["--interpreter=dap".to_string(), "--quiet".to_string()],
        AdapterKind::DelveDap => vec!["dap".to_string()],
        AdapterKind::CrawDap => {
            crate::lang::craw_tools::mode_args(&program, crate::lang::craw_tools::Mode::Dap)
        }
        _ => Vec::new(),
    };
    Some(Adapter {
        kind,
        program,
        args,
    })
}

/// The first adapter of `kinds` found (in that order); `configured` names
/// each kind's configured path.  `preferred` goes first when set.
pub fn find_first(
    kinds: &[AdapterKind],
    preferred: Option<AdapterKind>,
    configured: &dyn Fn(AdapterKind) -> String,
) -> Option<Adapter> {
    let mut order: Vec<AdapterKind> = preferred.into_iter().collect();
    order.extend(kinds.iter().copied().filter(|k| Some(*k) != preferred));
    order.into_iter().find_map(|k| find(k, &configured(k)))
}

/// What to install when no adapter of `kinds` is found.
pub fn install_guidance(language: &str, kinds: &[AdapterKind]) -> String {
    let mut s = format!(
        "No debug adapter for {language} was found. Install one of these, then start debugging again (or set its path in Tools > Options > Debugger):\n"
    );
    for k in kinds {
        s.push_str(&format!("\n- {}", k.install_hint()));
    }
    s
}

/// Whether `p` is inside `root`.
pub fn is_inside(p: &Path, root: &Path) -> bool {
    // The root's key once: each ancestor's costs a normalization (and, on Windows, a lookup).
    let root_key = crate::lsp::path_key(root);
    p.ancestors().any(|a| crate::lsp::path_key(a) == root_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_versions_newest_codelldb_folder_and_install_guidance_are_found() {
        assert_eq!(version_of("vadimcn.vscode-lldb-1.12.2"), [1, 12, 2]);
        assert_eq!(gdb_major("GNU gdb (GDB) 18.1"), Some(18));
        assert_eq!(
            gdb_major("GNU gdb (Ubuntu 12.1-0ubuntu1~22.04) 12.1"),
            Some(12)
        );
        let dir = std::env::temp_dir().join(format!("rs-codelldb-{}", std::process::id()));
        for v in ["1.9.0", "1.12.2", "1.10.0"] {
            let a = dir.join(format!("vadimcn.vscode-lldb-{v}")).join("adapter");
            std::fs::create_dir_all(&a).unwrap();
            std::fs::write(a.join(exe("codelldb")), "").unwrap();
        }
        let found = find_codelldb_in(std::slice::from_ref(&dir)).unwrap();
        assert!(
            found.to_string_lossy().contains("1.12.2"),
            "{}",
            found.display()
        );
        assert!(find(AdapterKind::LldbDap, "rs-no-such-adapter-xyz").is_none());
        let g = install_guidance("Rust", &[AdapterKind::CodeLldb, AdapterKind::LldbDap]);
        assert!(
            g.contains("CodeLLDB")
                && g.contains("lldb-dap")
                && g.contains("Tools > Options > Debugger")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_configured_craw_debugs_as_craw_dap() {
        let dir = std::env::temp_dir().join(format!("rs-crawdap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, args) in [("craw", vec!["dap".to_string()]), ("craw-dap", Vec::new())] {
            let program = dir.join(exe(name));
            std::fs::write(&program, "").unwrap();
            let found = find(AdapterKind::CrawDap, &program.to_string_lossy()).expect("found");
            assert_eq!((found.program, found.args), (program, args), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
