//! Installing what a language needs: its toolchain and its language
//! server, from a recipe each (data, below: [`RECIPES`]), always after
//! the user agreed to the exact commands.
//!
//! * A recipe names the commands of each platform: on Windows winget's
//!   package where the project publishes one (`zig.zig`, `zigtools.zls`,
//!   `nim.nim`, `astral-sh.uv`, `OpenJS.NodeJS.LTS`), else the tool's own
//!   installer (rustup for Rust, `rustup component add`, `nimble install`,
//!   `uv tool install`, `npm install --global`); on Linux and macOS the
//!   user-local installers (rustup, choosenim, uv) or Homebrew on macOS.
//!   Where there is none (Zig on Linux: the distribution's package needs
//!   `sudo`), the recipe is manual: the download page opens instead.
//! * A recipe may need another first (zls needs zig, nimlangserver
//!   nimble, the web servers npm): [`plan`] puts the missing ones first.
//! * [`confirmation`] is what the user agrees to: every command line, and
//!   where it installs.
//! * A [`Runner`] runs the steps (on a worker thread); tests give their
//!   own, so nothing is installed by them.  After winget the IDE's `PATH`
//!   lacks the new folders: [`refresh_path`] adds what the saved `PATH`
//!   (the registry) and the installers' usual folders have.

use std::path::PathBuf;

use super::ToolPaths;

/// Which of a language's programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The compiler or build tool.
    Toolchain,
    /// The language server.
    Server,
}

/// One command of a recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// A program and its arguments; the program is looked for when the
    /// step runs (an earlier step may have just installed it).
    Run(&'static [&'static str]),
    /// `npm install --global` of the web language servers
    /// ([`super::web::SERVER_PACKAGES`]).
    WebServers,
    /// The latest stable Rust with rustup ([`crate::toolchain::install_latest`],
    /// which Compile has always offered).
    Rustup,
    /// A release archive unpacked into the user's home folder
    /// ([`crate::sysdeps::userspace`]: cmake, ninja, zig, node; Linux).
    UserTool(&'static str),
}

/// How to install one program (see the module docs).
#[derive(Debug)]
pub struct Recipe {
    /// Its key (`zls`).
    pub key: &'static str,
    /// What it is, for people (`zls, the Zig language server`).
    pub name: &'static str,
    /// The recipes it needs installed first.
    pub needs: &'static [&'static str],
    pub windows: &'static [Cmd],
    pub macos: &'static [Cmd],
    pub linux: &'static [Cmd],
    /// Where it goes on Windows (`%VAR%` expanded when shown) and
    /// elsewhere (`~` is the home folder).
    pub windows_place: &'static str,
    pub unix_place: &'static str,
    /// Its download page (a manual recipe opens it).
    pub page: &'static str,
}

/// winget's command line for package id `id`: exact id, from the winget
/// source, no questions.
macro_rules! winget_install {
    ($id:literal) => {
        Cmd::Run(&[
            "winget",
            "install",
            "--id",
            $id,
            "--exact",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
    };
}

/// ghcup's own bootstrap script, non-interactive: GHC, cabal and the language server, without Stack
/// and without editing the shell profile (the IDE looks in ~/.ghcup/bin itself).
const HASKELL_BOOTSTRAP: &str = "set -e; export BOOTSTRAP_HASKELL_NONINTERACTIVE=1 BOOTSTRAP_HASKELL_INSTALL_NO_STACK=1 BOOTSTRAP_HASKELL_INSTALL_HLS=1; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://get-ghcup.haskell.org; sh \"$f\"; echo \"ghcup is in ~/.ghcup/bin: put it on your PATH\"";

const WINGET_PLACE: &str = "%LOCALAPPDATA%\\Microsoft\\WinGet\\Packages (its commands linked from %LOCALAPPDATA%\\Microsoft\\WinGet\\Links, on your PATH)";

const OPAM_SCRIPT: &str = "set -e; miss=\"\"; for t in gcc make patch unzip bzip2 curl git; do command -v $t >/dev/null 2>&1 || miss=\"$miss $t\"; done; if [ -n \"$miss\" ]; then echo \"OCaml's packages are built from source and need:$miss\"; echo \"Debian/Ubuntu: sudo apt install build-essential patch unzip bzip2 curl git bubblewrap\"; echo \"Fedora: sudo dnf install gcc make patch unzip bzip2 curl git bubblewrap\"; echo \"Arch: sudo pacman -S base-devel unzip bzip2 curl git bubblewrap\"; echo \"macOS: xcode-select --install\"; exit 1; fi; mkdir -p \"$HOME/.local/bin\"; export PATH=\"$HOME/.local/bin:$PATH\"; if ! command -v opam >/dev/null 2>&1; then os=$(uname -s | tr A-Z a-z); [ \"$os\" = darwin ] && os=macos; a=$(uname -m); case $a in aarch64|arm64) a=arm64;; esac; v=$(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/ocaml/opam/releases/latest | sed 's#.*/tag/##'); echo \"Downloading opam $v for $a-$os into ~/.local/bin\"; n=\"opam-$v-$a-$os\"; want=$(curl -fsSL \"https://api.github.com/repos/ocaml/opam/releases/tags/$v\" | grep -A40 \"\\\"name\\\": \\\"$n\\\"\" | grep -m1 '\"digest\"' | sed 's/.*sha256:\\([0-9a-f]*\\).*/\\1/'); test -n \"$want\" || { echo \"opam: the release publishes no SHA-256 for $n\"; exit 1; }; f=\"$HOME/.local/bin/opam.part\"; curl -fsSL -o \"$f\" \"https://github.com/ocaml/opam/releases/download/$v/$n\"; got=$( (sha256sum \"$f\" 2>/dev/null || shasum -a 256 \"$f\") | cut -d' ' -f1); [ \"$got\" = \"$want\" ] || { rm -f \"$f\"; echo \"opam: the download does not match the SHA-256 the release publishes\"; exit 1; }; chmod +x \"$f\"; mv \"$f\" \"$HOME/.local/bin/opam\"; fi; if [ ! -f \"$HOME/.opam/config\" ]; then sb=\"\"; if ! bwrap --unshare-user --bind / / true >/dev/null 2>&1; then sb=\"--disable-sandboxing\"; echo \"bubblewrap is not usable here: opam's build sandbox is off (install bubblewrap and allow user namespaces to turn it on)\"; fi; opam init --bare -y --no-setup $sb; fi; opam --version";
/// Windows: the same as [`OCAML_SWITCH_SCRIPT`]. A switch named `default` that is already there (an earlier install, or one that stopped
/// half way) is kept, never created again; one without a compiler gets the compiler; dune is installed into it.
const OCAML_SWITCH_SCRIPT_WINDOWS: &str = r#"$ErrorActionPreference = 'Continue'; $have = @(& opam switch list --short 2>$null | ForEach-Object { "$_".Trim() }) -contains 'default'; if (-not $have) { & opam switch create default ocaml-base-compiler.5.3.0 -y; if ($LASTEXITCODE) { exit $LASTEXITCODE } } else { & opam exec --switch=default -- ocaml -version *> $null; if ($LASTEXITCODE) { & opam install -y --switch=default ocaml-base-compiler.5.3.0; if ($LASTEXITCODE) { exit $LASTEXITCODE } } else { Write-Output 'The opam switch default exists' } }; & opam install -y --switch=default dune; exit $LASTEXITCODE"#;
const OCAML_SWITCH_SCRIPT: &str = "set -e; export PATH=\"$HOME/.local/bin:$PATH\"; if opam switch list --short 2>/dev/null | grep -qx default; then if opam exec --switch=default -- ocaml -version >/dev/null 2>&1; then echo \"The opam switch default exists\"; else echo \"The opam switch default has no working compiler (an earlier install stopped): finishing it\"; opam install -y --switch=default ocaml-base-compiler.5.3.0; fi; else opam switch create default ocaml-base-compiler.5.3.0 -y; fi; eval \"$(opam env --switch=default --set-switch)\"; opam install -y dune";

/// Every recipe.  The winget ids were checked with `winget show --id <id>
/// --exact --source winget`.
pub static RECIPES: &[Recipe] = &[
    Recipe {
        key: "rust",
        name: "Rust (cargo, rustc and rust-analyzer, with rustup)",
        needs: &[],
        windows: &[Cmd::Rustup],
        macos: &[Cmd::Rustup],
        linux: &[Cmd::Rustup],
        windows_place: "%USERPROFILE%\\.rustup and %USERPROFILE%\\.cargo\\bin (for your account; rustup adds the folder to your PATH)",
        unix_place: "~/.rustup and ~/.cargo/bin",
        page: "https://rustup.rs",
    },
    Recipe {
        key: "rust-analyzer",
        name: "rust-analyzer, the Rust language server",
        needs: &["rust"],
        windows: &[Cmd::Run(&["rustup", "component", "add", "rust-analyzer"])],
        macos: &[Cmd::Run(&["rustup", "component", "add", "rust-analyzer"])],
        linux: &[Cmd::Run(&["rustup", "component", "add", "rust-analyzer"])],
        windows_place: "the current Rust toolchain in %USERPROFILE%\\.rustup",
        unix_place: "the current Rust toolchain in ~/.rustup",
        page: "https://rust-analyzer.github.io/book/rust_analyzer_binary.html",
    },
    Recipe {
        key: "nim",
        name: "Nim (nim and nimble)",
        needs: &[],
        windows: &[winget_install!("nim.nim")],
        macos: &[Cmd::Run(&[
            "sh",
            "-c",
            "set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://nim-lang.org/choosenim/init.sh; sh \"$f\" -y",
        ])],
        linux: &[Cmd::Run(&[
            "sh",
            "-c",
            "set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://nim-lang.org/choosenim/init.sh; sh \"$f\" -y",
        ])],
        windows_place: WINGET_PLACE,
        unix_place: "~/.choosenim, its commands in ~/.nimble/bin",
        page: "https://nim-lang.org/install.html",
    },
    Recipe {
        key: "nim-cc",
        name: "A C compiler for Nim (MinGW-w64 gcc)",
        needs: &[],
        windows: &[winget_install!("BrechtSanders.WinLibs.POSIX.UCRT")],
        macos: &[Cmd::Run(&["xcode-select", "--install"])],
        // The distribution's package needs sudo: the message shows the command.
        linux: &[],
        windows_place: WINGET_PLACE,
        unix_place: "the system's folders (Apple's command line tools)",
        page: "https://nim-lang.org/install_unix.html",
    },
    Recipe {
        key: "nimlangserver",
        name: "nimlangserver, the Nim language server",
        // Installing it builds with a C compiler.
        needs: &["nim", "nim-cc"],
        windows: &[Cmd::Run(&["nimble", "install", "-y", "nimlangserver"])],
        macos: &[Cmd::Run(&["nimble", "install", "-y", "nimlangserver"])],
        linux: &[Cmd::Run(&["nimble", "install", "-y", "nimlangserver"])],
        windows_place: "%USERPROFILE%\\.nimble\\bin",
        unix_place: "~/.nimble/bin",
        page: "https://github.com/nim-lang/langserver",
    },
    Recipe {
        key: "zig",
        name: "Zig",
        needs: &[],
        windows: &[winget_install!("zig.zig")],
        macos: &[Cmd::Run(&["brew", "install", "zig"])],
        linux: &[Cmd::UserTool("zig")],
        windows_place: WINGET_PLACE,
        unix_place: "~/.local/share/final-forge/tools/zig-* (Linux, for your account) or Homebrew's folder",
        page: "https://ziglang.org/download/",
    },
    Recipe {
        key: "zls",
        name: "zls, the Zig language server",
        needs: &["zig"],
        windows: &[winget_install!("zigtools.zls")],
        macos: &[Cmd::Run(&["brew", "install", "zls"])],
        linux: &[],
        windows_place: WINGET_PLACE,
        unix_place: "Homebrew's folder",
        page: "https://github.com/zigtools/zls/releases",
    },
    Recipe {
        key: "uv",
        name: "uv, the Python package and project manager",
        needs: &[],
        windows: &[winget_install!("astral-sh.uv")],
        macos: &[Cmd::Run(&[
            "sh",
            "-c",
            "set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://astral.sh/uv/install.sh; sh \"$f\"",
        ])],
        linux: &[Cmd::Run(&[
            "sh",
            "-c",
            "set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://astral.sh/uv/install.sh; sh \"$f\"",
        ])],
        windows_place: WINGET_PLACE,
        unix_place: "~/.local/bin",
        page: "https://docs.astral.sh/uv/getting-started/installation/",
    },
    Recipe {
        key: "python-server",
        name: "basedpyright, a Python language server",
        needs: &["uv"],
        windows: &[
            Cmd::Run(&["uv", "tool", "install", "basedpyright"]),
            Cmd::Run(&["uv", "tool", "update-shell"]),
        ],
        macos: &[
            Cmd::Run(&["uv", "tool", "install", "basedpyright"]),
            Cmd::Run(&["uv", "tool", "update-shell"]),
        ],
        linux: &[
            Cmd::Run(&["uv", "tool", "install", "basedpyright"]),
            Cmd::Run(&["uv", "tool", "update-shell"]),
        ],
        windows_place: "%USERPROFILE%\\.local\\bin (uv's tools; uv adds it to your PATH)",
        unix_place: "~/.local/bin (uv's tools)",
        page: "https://docs.basedpyright.com/latest/installation/command-line-and-language-server/",
    },
    // Craw's tools are one executable (craw, with craw repl, craw lsp and craw dap); the
    // Windows installer bundles it, elsewhere cargo builds it from source.
    Recipe {
        key: "craw",
        name: "the Craw tools (craw, with craw repl, craw lsp and craw dap)",
        needs: &["rust"],
        windows: &[Cmd::Run(&[
            "cargo",
            "install",
            "--git",
            "https://github.com/raviteja-bhupatiraju/Craw",
            "--locked",
        ])],
        macos: &[Cmd::Run(&[
            "cargo",
            "install",
            "--git",
            "https://github.com/raviteja-bhupatiraju/Craw",
            "--locked",
        ])],
        linux: &[Cmd::Run(&[
            "cargo",
            "install",
            "--git",
            "https://github.com/raviteja-bhupatiraju/Craw",
            "--locked",
        ])],
        windows_place: "%USERPROFILE%\\.cargo\\bin (the installer of Final Forge bundles them in its craw folder instead)",
        unix_place: "~/.cargo/bin",
        page: "https://github.com/raviteja-bhupatiraju/Craw",
    },
    // Go: the toolchain from go.dev (Linux: the tarball, unpacked for the user in
    // ~/.local/go), the tools with `go install`.
    Recipe {
        key: "go",
        name: "Go",
        needs: &[],
        windows: &[winget_install!("GoLang.Go")],
        macos: &[Cmd::Run(&["brew", "install", "go"])],
        linux: &[Cmd::UserTool("go")],
        windows_place: "%ProgramFiles%\\Go (the MSI asks for administrator rights; its bin folder is put on your PATH)",
        unix_place: "~/.local/share/final-forge/tools/go-<version> (Linux, for your account) or Homebrew's folder",
        page: "https://go.dev/dl/",
    },
    Recipe {
        key: "gopls",
        name: "gopls, the Go language server",
        needs: &["go"],
        windows: &[Cmd::Run(&[
            "go",
            "install",
            "golang.org/x/tools/gopls@latest",
        ])],
        macos: &[Cmd::Run(&[
            "go",
            "install",
            "golang.org/x/tools/gopls@latest",
        ])],
        linux: &[Cmd::Run(&[
            "go",
            "install",
            "golang.org/x/tools/gopls@latest",
        ])],
        windows_place: "%USERPROFILE%\\go\\bin (GOPATH\\bin)",
        unix_place: "~/go/bin (GOPATH/bin)",
        page: "https://pkg.go.dev/golang.org/x/tools/gopls",
    },
    Recipe {
        key: "dlv",
        name: "Delve (dlv), the Go debugger",
        needs: &["go"],
        windows: &[Cmd::Run(&[
            "go",
            "install",
            "github.com/go-delve/delve/cmd/dlv@latest",
        ])],
        macos: &[Cmd::Run(&[
            "go",
            "install",
            "github.com/go-delve/delve/cmd/dlv@latest",
        ])],
        linux: &[Cmd::Run(&[
            "go",
            "install",
            "github.com/go-delve/delve/cmd/dlv@latest",
        ])],
        windows_place: "%USERPROFILE%\\go\\bin (GOPATH\\bin)",
        unix_place: "~/go/bin (GOPATH/bin)",
        page: "https://github.com/go-delve/delve",
    },
    // Haskell: ghcup, the official installer, puts GHC, cabal and the language server in the user's
    // account (~/.ghcup); no administrator rights.  The tools of the editor are built with cabal.
    Recipe {
        key: "haskell",
        name: "Haskell (GHC, cabal and haskell-language-server, with ghcup)",
        needs: &[],
        windows: &[Cmd::Run(&[
            "powershell",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            // The script's MSYS2 first-run step is `Start-Process cmd.exe ... -Wait`, which opens a console window of
            // its own: -NoNewWindow keeps it in ours (hidden), so its output reaches the Output pane.
            "Set-ExecutionPolicy Bypass -Scope Process -Force; [System.Net.ServicePointManager]::SecurityProtocol = [System.Net.ServicePointManager]::SecurityProtocol -bor 3072; $s = \"$(Invoke-WebRequest https://www.haskell.org/ghcup/sh/bootstrap-haskell.ps1 -UseBasicParsing)\"; $s = $s.Replace('Start-Process cmd.exe -ArgumentList', 'Start-Process cmd.exe -NoNewWindow -ArgumentList'); Invoke-Command -ScriptBlock ([ScriptBlock]::Create($s)) -ArgumentList $false",
        ])],
        macos: &[Cmd::Run(&["sh", "-c", HASKELL_BOOTSTRAP])],
        linux: &[Cmd::Run(&["sh", "-c", HASKELL_BOOTSTRAP])],
        windows_place: "C:\\ghcup (ghcup's default for your account; GHC, cabal and the language server)",
        unix_place: "~/.ghcup (GHC, cabal, haskell-language-server) and ~/.cabal (packages); several GB, 10 to 30 minutes",
        page: "https://www.haskell.org/ghcup/",
    },
    Recipe {
        key: "hls",
        name: "haskell-language-server, the Haskell language server",
        needs: &["haskell"],
        windows: &[Cmd::Run(&[
            "ghcup",
            "install",
            "hls",
            "recommended",
            "--set",
        ])],
        macos: &[Cmd::Run(&[
            "ghcup",
            "install",
            "hls",
            "recommended",
            "--set",
        ])],
        linux: &[Cmd::Run(&[
            "ghcup",
            "install",
            "hls",
            "recommended",
            "--set",
        ])],
        windows_place: "C:\\ghcup\\bin (haskell-language-server-wrapper)",
        unix_place: "~/.ghcup/bin (haskell-language-server-wrapper)",
        page: "https://haskell-language-server.readthedocs.io/en/latest/installation.html",
    },
    Recipe {
        key: "hlint",
        name: "hlint, suggestions for Haskell code (optional)",
        needs: &["haskell"],
        windows: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hlint",
        ])],
        macos: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hlint",
        ])],
        linux: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hlint",
        ])],
        windows_place: "%APPDATA%\\cabal\\bin",
        unix_place: "~/.cabal/bin (built from Hackage)",
        page: "https://github.com/ndmitchell/hlint",
    },
    Recipe {
        key: "ormolu",
        name: "ormolu, the Haskell formatter (optional)",
        needs: &["haskell"],
        windows: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "ormolu",
        ])],
        macos: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "ormolu",
        ])],
        linux: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "ormolu",
        ])],
        windows_place: "%APPDATA%\\cabal\\bin",
        unix_place: "~/.cabal/bin (built from Hackage)",
        page: "https://github.com/tweag/ormolu",
    },
    Recipe {
        key: "hoogle",
        name: "hoogle, search Haskell functions by name or type (optional)",
        needs: &["haskell"],
        windows: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hoogle",
        ])],
        macos: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hoogle",
        ])],
        linux: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "hoogle",
        ])],
        windows_place: "%APPDATA%\\cabal\\bin",
        unix_place: "~/.cabal/bin (built from Hackage)",
        page: "https://hoogle.haskell.org/",
    },
    Recipe {
        key: "haskell-debug-adapter",
        name: "haskell-debug-adapter, debugs Haskell programs in GHCi (optional)",
        needs: &["haskell"],
        windows: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "haskell-debug-adapter",
        ])],
        macos: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "haskell-debug-adapter",
        ])],
        linux: &[Cmd::Run(&[
            "cabal",
            "install",
            "--overwrite-policy=always",
            "haskell-debug-adapter",
        ])],
        windows_place: "%APPDATA%\\cabal\\bin",
        unix_place: "~/.cabal/bin (built from Hackage)",
        page: "https://github.com/phoityne/haskell-debug-adapter",
    },
    // OCaml: opam (the package manager) from its release binary in ~/.local/bin, then a switch with the compiler and
    // dune, then ocaml-lsp-server and ocamlformat; all in the user's account (~/.opam), no administrator rights.
    // A first install builds the compiler from source: 5 to 15 minutes and about 2 GB.
    Recipe {
        key: "opam",
        name: "opam, the OCaml package manager",
        needs: &[],
        windows: &[
            winget_install!("OCaml.opam"),
            Cmd::Run(&["opam", "init", "--bare", "-y", "--no-setup"]),
        ],
        macos: &[Cmd::Run(&["sh", "-c", OPAM_SCRIPT])],
        linux: &[Cmd::Run(&["sh", "-c", OPAM_SCRIPT])],
        windows_place: "%LOCALAPPDATA%\\Microsoft\\WinGet\\Packages (winget) and %LOCALAPPDATA%\\opam (opam sets up its own Cygwin there at init)",
        unix_place: "~/.local/bin/opam and ~/.opam (needs gcc, make, patch, unzip, bzip2, curl, git; bubblewrap for the build sandbox)",
        page: "https://opam.ocaml.org/doc/Install.html",
    },
    Recipe {
        key: "ocaml",
        name: "OCaml (the compiler ocamlopt and dune, in an opam switch)",
        needs: &["opam"],
        windows: &[Cmd::Run(&[
            "powershell",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            OCAML_SWITCH_SCRIPT_WINDOWS,
        ])],
        macos: &[Cmd::Run(&["sh", "-c", OCAML_SWITCH_SCRIPT])],
        linux: &[Cmd::Run(&["sh", "-c", OCAML_SWITCH_SCRIPT])],
        windows_place: "%LOCALAPPDATA%\\opam\\default",
        unix_place: "~/.opam/default (builds the compiler from source: 5 to 15 minutes, about 2 GB)",
        page: "https://ocaml.org/install",
    },
    Recipe {
        key: "ocaml-lsp",
        name: "ocaml-lsp-server (ocamllsp), merlin and ocamlformat",
        needs: &["opam", "ocaml"],
        windows: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "ocaml-lsp-server",
            "ocamlformat",
            "merlin",
        ])],
        macos: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "ocaml-lsp-server",
            "ocamlformat",
            "merlin",
        ])],
        linux: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "ocaml-lsp-server",
            "ocamlformat",
            "merlin",
        ])],
        windows_place: "the current opam switch (%LOCALAPPDATA%\\opam\\default\\bin)",
        unix_place: "the current opam switch (~/.opam/default/bin)",
        page: "https://github.com/ocaml/ocaml-lsp#installation",
    },
    Recipe {
        key: "ocaml-tools",
        name: "OCaml developer tools: utop, odoc, menhir, alcotest, ppx_expect (optional)",
        needs: &["opam", "ocaml"],
        windows: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "utop",
            "odoc",
            "menhir",
            "alcotest",
            "ppx_expect",
        ])],
        macos: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "utop",
            "odoc",
            "menhir",
            "alcotest",
            "ppx_expect",
        ])],
        linux: &[Cmd::Run(&[
            "opam",
            "install",
            "-y",
            "utop",
            "odoc",
            "menhir",
            "alcotest",
            "ppx_expect",
        ])],
        windows_place: "the current opam switch",
        unix_place: "the current opam switch (~/.opam/default)",
        page: "https://ocaml.org/docs/tools",
    },
    // C and C++: clangd comes from the LLVM project's own release (unpacked into the user's
    // account); the compiler is the system's (a package manager needs sudo: shown, not run).
    Recipe {
        key: "cpp-compiler",
        name: "A C and C++ compiler (MinGW-w64 GCC on Windows, the command line tools on macOS)",
        needs: &["cmake"],
        windows: &[winget_install!("BrechtSanders.WinLibs.POSIX.UCRT")],
        macos: &[Cmd::Run(&["xcode-select", "--install"])],
        // The distribution's package needs sudo (sudo apt install build-essential cmake): the message shows it.
        linux: &[],
        windows_place: WINGET_PLACE,
        unix_place: "the system's folders (sudo apt install build-essential cmake gdb)",
        page: "https://gcc.gnu.org/install/",
    },
    Recipe {
        key: "clangd",
        name: "clangd, the C and C++ language server",
        needs: &[],
        windows: &[Cmd::Run(&[
            "powershell",
            "-NoProfile",
            "-Command",
            "$ErrorActionPreference='Stop'; $r=Invoke-RestMethod https://api.github.com/repos/clangd/clangd/releases/latest; $a=$r.assets | Where-Object { $_.name -like 'clangd-windows-*.zip' } | Select-Object -First 1; $d=Join-Path $env:LOCALAPPDATA 'clangd'; New-Item -ItemType Directory -Force $d | Out-Null; $z=Join-Path $env:TEMP $a.name; Invoke-WebRequest $a.browser_download_url -OutFile $z; $want=(\"$($a.digest)\" -replace '^sha256:','').ToLower(); if (-not $want -or (Get-FileHash $z -Algorithm SHA256).Hash.ToLower() -ne $want) { Remove-Item $z -Force; throw 'clangd: the download does not match the SHA-256 the release publishes' }; Expand-Archive -Force $z $d; Remove-Item $z; Write-Output ('clangd is in ' + $d)",
        ])],
        macos: &[Cmd::Run(&["brew", "install", "llvm"])],
        linux: &[Cmd::UserTool("clangd")],
        windows_place: "%LOCALAPPDATA%\\clangd (for your account, no administrator rights; winget install LLVM.LLVM installs the whole LLVM instead)",
        unix_place: "~/.local/share/final-forge/tools/clangd-<version> (Linux x86-64, for your account) or Homebrew's llvm (macOS)",
        page: "https://github.com/clangd/clangd/releases",
    },
    Recipe {
        key: "cmake",
        name: "CMake",
        needs: &[],
        windows: &[winget_install!("Kitware.CMake")],
        macos: &[Cmd::Run(&["brew", "install", "cmake"])],
        linux: &[Cmd::UserTool("cmake")],
        windows_place: WINGET_PLACE,
        unix_place: "~/.local/share/final-forge/tools/cmake-* (Linux, for your account; or the system's package: Install missing tools) or Homebrew's folder",
        page: "https://cmake.org/download/",
    },
    Recipe {
        key: "ninja",
        name: "Ninja, the build tool CMake and Meson use",
        needs: &[],
        windows: &[winget_install!("Ninja-build.Ninja")],
        macos: &[Cmd::Run(&["brew", "install", "ninja"])],
        linux: &[Cmd::UserTool("ninja")],
        windows_place: WINGET_PLACE,
        unix_place: "~/.local/share/final-forge/tools/ninja-* (Linux, for your account; or the system's package: Install missing tools) or Homebrew's folder",
        page: "https://github.com/ninja-build/ninja/releases",
    },
    // Qt for the optional Qt backend (Linux): the Qt project's installer, aqtinstall.
    Recipe {
        key: "qt",
        name: "Qt 6 (the optional Qt backend)",
        needs: &[],
        windows: &[],
        macos: &[Cmd::Run(&["brew", "install", "qt@6"])],
        linux: &[Cmd::UserTool("qt")],
        windows_place: "",
        unix_place: "~/.local/share/final-forge/tools/qt (a large download; the system's Qt 6 packages are smaller: Install missing tools)",
        page: "https://doc.qt.io/qt-6/get-and-install-qt.html",
    },
    Recipe {
        key: "vs-buildtools",
        name: "Visual Studio Build Tools (the C++ compiler, linker and Windows SDK of Microsoft)",
        needs: &[],
        windows: &[Cmd::Run(&[
            "winget",
            "install",
            "--id",
            "Microsoft.VisualStudio.2022.BuildTools",
            "--exact",
            "--source",
            "winget",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--override",
            "--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --passive",
        ])],
        macos: &[],
        linux: &[],
        windows_place: "%ProgramFiles(x86)%\\Microsoft Visual Studio\\2022\\BuildTools (administrator rights are asked; several GB)",
        unix_place: "",
        page: "https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022",
    },
    Recipe {
        key: "node",
        name: "Node.js (node and npm)",
        needs: &[],
        windows: &[winget_install!("OpenJS.NodeJS.LTS")],
        macos: &[Cmd::Run(&["brew", "install", "node"])],
        linux: &[Cmd::UserTool("node")],
        windows_place: "%ProgramFiles%\\nodejs (Windows asks for administrator rights)",
        unix_place: "~/.local/share/final-forge/tools/node-* (Linux, for your account) or Homebrew's folder",
        page: "https://nodejs.org/en/download",
    },
    Recipe {
        key: "web-servers",
        name: "the HTML, CSS, JSON and TypeScript language servers",
        needs: &["node"],
        windows: &[Cmd::WebServers],
        macos: &[Cmd::WebServers],
        linux: &[Cmd::WebServers],
        windows_place: "%APPDATA%\\npm (npm's global folder)",
        unix_place: "npm's global folder (npm prefix --global)",
        page: "https://github.com/hrsh7th/vscode-langservers-extracted",
    },
    // Optional: no language needs it (HTML and CSS use it when it is
    // there), so nothing offers it but Tools > Set Up Languages.
    Recipe {
        key: "emmet",
        name: "emmet-language-server, Emmet abbreviations in HTML and CSS (optional)",
        needs: &["node"],
        windows: &[Cmd::Run(&[
            "npm",
            "install",
            "--global",
            super::web_install::EMMET_PACKAGE,
        ])],
        macos: &[Cmd::Run(&[
            "npm",
            "install",
            "--global",
            super::web_install::EMMET_PACKAGE,
        ])],
        linux: &[Cmd::Run(&[
            "npm",
            "install",
            "--global",
            super::web_install::EMMET_PACKAGE,
        ])],
        windows_place: "%APPDATA%\\npm (npm's global folder)",
        unix_place: "npm's global folder (npm prefix --global)",
        page: "https://github.com/olrtg/emmet-language-server",
    },
    // The installer builders of Project > Deployment.
    Recipe {
        key: "innosetup",
        name: "Inno Setup 6, the Windows setup compiler (Project > Deployment)",
        needs: &[],
        windows: &[Cmd::Run(&[
            "winget",
            "install",
            "--id",
            "JRSoftware.InnoSetup",
            "--exact",
            "--source",
            "winget",
            "--scope",
            "user",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])],
        macos: &[],
        linux: &[],
        windows_place: "%LOCALAPPDATA%\\Programs\\Inno Setup 6 (for your account, no administrator rights)",
        unix_place: "",
        page: "https://jrsoftware.org/isdl.php",
    },
    Recipe {
        key: "wix",
        name: "WiX Toolset 5, the Windows Installer (.msi) builder (Project > Deployment)",
        needs: &[],
        windows: &[Cmd::Run(&[
            "dotnet",
            "tool",
            "install",
            "--global",
            "wix",
            "--version",
            "5.0.2",
        ])],
        macos: &[],
        linux: &[],
        windows_place: "%USERPROFILE%\\.dotnet\\tools (a .NET global tool; needs the .NET SDK. Version 5: WiX 6 and later refuse to build until their Open Source Maintenance Fee EULA is accepted)",
        unix_place: "",
        page: "https://wixtoolset.org/docs/intro/",
    },
];

/// The recipes no language needs (offered only by Tools > Set Up
/// Languages).
pub const OPTIONAL: &[&str] = &[
    "nim-cc",
    "emmet",
    "ocaml-tools",
    "hlint",
    "ormolu",
    "hoogle",
    "haskell-debug-adapter",
];

/// Recipe `key`.
pub fn recipe(key: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.key == key)
}

/// The recipe of language `lang`'s toolchain or server.
pub fn recipe_for(lang: &str, part: Part) -> Option<&'static Recipe> {
    let key = match (lang, part) {
        ("rust", Part::Toolchain) => "rust",
        ("rust", Part::Server) => "rust-analyzer",
        ("nim", Part::Toolchain) => "nim",
        ("nim", Part::Server) => "nimlangserver",
        ("zig", Part::Toolchain) => "zig",
        ("zig", Part::Server) => "zls",
        ("python", Part::Toolchain) => "uv",
        ("python", Part::Server) => "python-server",
        ("craw", _) => "craw",
        ("go", Part::Toolchain) => "go",
        ("go", Part::Server) => "gopls",
        ("haskell", Part::Toolchain) => "haskell",
        ("haskell", Part::Server) => "hls",
        ("ocaml", Part::Toolchain) => "ocaml",
        ("ocaml", Part::Server) => "ocaml-lsp",
        ("cpp", Part::Toolchain) => "cpp-compiler",
        ("cpp", Part::Server) => "clangd",
        ("javascript", Part::Toolchain) => "node",
        (l, Part::Server) if super::web_install::is_web(l) => "web-servers",
        _ => return None,
    };
    recipe(key)
}

/// The languages a recipe serves (the web servers serve four).
pub fn languages_of(key: &str) -> Vec<&'static str> {
    // The C compiler serves Nim's builds and its language server's installation.
    if key == "nim-cc" {
        return vec!["nim"];
    }
    super::all()
        .iter()
        .map(|l| l.id())
        .filter(|id| {
            [Part::Toolchain, Part::Server]
                .iter()
                .any(|p| recipe_for(id, *p).is_some_and(|r| r.key == key))
        })
        .collect()
}

/// Where the IDE runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

impl Recipe {
    /// Its commands on `platform` (empty: manual).
    pub fn commands(&self, platform: Platform) -> &'static [Cmd] {
        match platform {
            Platform::Windows => self.windows,
            Platform::MacOs => self.macos,
            Platform::Linux => self.linux,
        }
    }
    /// Where it installs on `platform`, with the folders spelled out.
    pub fn place(&self, platform: Platform) -> String {
        if platform == Platform::Windows {
            expand_vars(self.windows_place)
        } else {
            expand_home(self.unix_place)
        }
    }
}

/// `%NAME%` replaced by the variable's value (kept when it is not set).
fn expand_vars(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else {
            break;
        };
        let name = &rest[a + 1..a + 1 + b];
        out.push_str(&rest[..a]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[a..a + b + 2]),
        }
        rest = &rest[a + b + 2..];
    }
    out.push_str(rest);
    out
}

fn expand_home(text: &str) -> String {
    match super::home_dir() {
        Some(h) => text.replace('~', &h.to_string_lossy()),
        None => text.to_string(),
    }
}

/// A step of an installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The recipe it belongs to.
    pub recipe: &'static str,
    pub cmd: Cmd,
}

impl Step {
    /// Its command line, as shown to the user.
    pub fn display(&self) -> String {
        match self.cmd {
            Cmd::Run(argv) => command_line(argv),
            Cmd::WebServers => super::web_install::install_command(),
            Cmd::Rustup => crate::toolchain::install_latest_description(),
            Cmd::UserTool(key) => crate::sysdeps::userspace::describe(key),
        }
    }
}

/// `argv` as a command line (arguments with spaces quoted).
pub fn command_line(argv: &[&str]) -> String {
    argv.iter()
        .map(|a| {
            if a.contains(' ') || a.is_empty() {
                format!("\"{a}\"")
            } else {
                a.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What an installation does: the recipes it runs, in order, and those
/// the user installs by hand (no command here, or no installer program).
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub recipes: Vec<&'static Recipe>,
    pub manual: Vec<&'static Recipe>,
    pub platform: Option<Platform>,
}

/// The programs a recipe's commands start that do not come from another
/// recipe: without them the recipe is manual.
const INSTALLERS: &[&str] = &["winget", "brew", "sh", "curl", "powershell"];

/// The plan that installs `wanted`: each one's missing prerequisites first
/// (`found` says which are there), none twice; a recipe with no commands
/// on `platform`, or whose installer program (winget, brew, sh) `has`
/// does not find, is manual, and so is what needs a manual one.
pub fn plan(
    wanted: &[&'static Recipe],
    found: &dyn Fn(&str) -> bool,
    platform: Platform,
    has: &dyn Fn(&str) -> bool,
) -> Plan {
    fn add(
        r: &'static Recipe,
        wanted: bool,
        found: &dyn Fn(&str) -> bool,
        platform: Platform,
        has: &dyn Fn(&str) -> bool,
        p: &mut Plan,
    ) {
        if p.recipes.iter().chain(&p.manual).any(|x| x.key == r.key) || (!wanted && found(r.key)) {
            return;
        }
        for n in r.needs {
            if let Some(n) = recipe(n) {
                add(n, false, found, platform, has, p);
            }
        }
        let cmds = r.commands(platform);
        let runnable = !cmds.is_empty()
            && cmds.iter().all(|c| match c {
                Cmd::Run(argv) => !INSTALLERS.contains(&argv[0]) || has(argv[0]),
                Cmd::Rustup | Cmd::WebServers | Cmd::UserTool(_) => true,
            });
        let after_manual = r.needs.iter().any(|n| p.manual.iter().any(|m| m.key == *n));
        if runnable && !after_manual {
            p.recipes.push(r)
        } else {
            p.manual.push(r)
        }
    }
    let mut p = Plan {
        platform: Some(platform),
        ..Plan::default()
    };
    for r in wanted {
        add(r, true, found, platform, has, &mut p);
    }
    p
}

impl Plan {
    /// The steps to run, in order.
    pub fn steps(&self) -> Vec<Step> {
        let platform = self.platform.unwrap_or_else(Platform::current);
        self.recipes
            .iter()
            .flat_map(|r| {
                r.commands(platform).iter().map(|c| Step {
                    recipe: r.key,
                    cmd: *c,
                })
            })
            .collect()
    }
    /// The languages whose programs it installs (their servers start
    /// again afterwards).
    pub fn languages(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for r in &self.recipes {
            for l in languages_of(r.key) {
                if !out.contains(&l) {
                    out.push(l);
                }
            }
        }
        out
    }
    /// The recipes' short names (`zig and zls`).
    pub fn names(&self) -> String {
        let names: Vec<&str> = self.recipes.iter().map(|r| short_name(r)).collect();
        match names.as_slice() {
            [] => String::new(),
            [one] => one.to_string(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }
}

/// A recipe's name up to its first comma or bracket (`zls`).
pub fn short_name(r: &Recipe) -> &'static str {
    let n = r.name;
    n[..n.find([',', '(']).unwrap_or(n.len())].trim()
}

/// What the user agrees to: what is installed and where, every command
/// line, and what they install themselves.
pub fn confirmation(plan: &Plan) -> String {
    let platform = plan.platform.unwrap_or_else(Platform::current);
    let mut s = String::new();
    if !plan.recipes.is_empty() {
        // An installer is the user's own action: not blocked, but not silent about it.
        if crate::network::offline() {
            s.push_str("Offline mode is on (Tools > Options > Packages), but installing downloads from the network.\n\n");
        }
        s.push_str("Final Forge will install:\n");
        for r in &plan.recipes {
            s.push_str(&format!(
                "  \u{2022} {}\n     into {}\n",
                r.name,
                r.place(platform)
            ));
        }
        s.push_str("\nby running:\n");
        for step in plan.steps() {
            s.push_str(&format!("  {}\n", step.display()));
        }
        s.push_str("\nThe Output pane shows what they print; the language servers start for the open files when it is done.");
    }
    if !plan.manual.is_empty() {
        if !s.is_empty() {
            s.push_str("\n\n");
        }
        s.push_str("Final Forge cannot install these here; their download pages say how:\n");
        for r in &plan.manual {
            s.push_str(&format!("  \u{2022} {}: {}\n", r.name, r.page));
        }
    }
    s.trim_end().to_string()
}

// ---- finding what is installed -----------------------------------------------------

/// Whether recipe `key`'s program is installed (`paths`: each language's
/// paths of Tools > Options > Languages).  May start a program (zls's
/// version): call it from a worker.
pub fn found(key: &str, paths: &dyn Fn(&str) -> ToolPaths) -> bool {
    match key {
        "rust" => crate::toolchain::cargo().is_some(),
        "nim-cc" => super::nim_cc::available(),
        "cmake" | "ninja" | "clangd" => resolve_program(key).is_some(),
        "qt" => crate::sysdeps::detect::present(
            crate::sysdeps::Dep::Qt6,
            &crate::sysdeps::detect::SystemProbe,
        ),
        "innosetup" => {
            crate::deploy::tools::find_iscc(&crate::deploy::tools::ToolEnv::system()).is_some()
        }
        "wix" => crate::deploy::tools::find_wix(&crate::deploy::tools::ToolEnv::system()).is_some(),
        "web-servers" => super::web_install::IDS.iter().all(|id| {
            super::by_id(id)
                .and_then(|l| l.server())
                .is_some_and(|s| s.command(&paths(id)).is_some())
        }),
        _ => super::all()
            .iter()
            .find_map(|l| l.tool_present(key, &paths(l.id())))
            .unwrap_or(false),
    }
}

/// The folders installers put programs in, which the running IDE's `PATH`
/// may lack.
pub fn install_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let winget = PathBuf::from(local).join("Microsoft").join("WinGet");
        dirs.push(winget.join("Links"));
        // A portable package (opam, zls...) already installed has its program in its own folder; its Links alias
        // can be missing (winget said "already installed" and made none), so each package's folder is searched too.
        for e in std::fs::read_dir(winget.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
        {
            dirs.push(e.path());
            dirs.push(e.path().join("bin"));
        }
    }
    dirs.extend(crate::toolchain::cargo_bin_dir());
    // Languages in crates of their own (GHC, cabal and HLS from ghcup...).
    dirs.extend(super::all().iter().flat_map(|l| l.tool_dirs()));
    // A C compiler for Nim (WinLibs unpacked by winget, Nim's own mingw).
    dirs.extend(
        super::nim_cc::usual_dirs(super::find_on_path("nim").as_deref())
            .into_iter()
            .filter(|d| {
                let d = d.to_string_lossy();
                d.contains("WinLibs") || d.contains("dist")
            }),
    );
    // Tools unpacked into the home folder (Linux): Install in my home folder.
    if cfg!(target_os = "linux") {
        dirs.extend(
            crate::sysdeps::userspace::tools_dir()
                .map(|d| crate::sysdeps::userspace::bin_dirs(&d))
                .unwrap_or_default(),
        );
        if let Some(h) = super::home_dir() {
            // The clangd recipe unpacks to ~/tools/clangd/clangd_<version>.
            for e in std::fs::read_dir(h.join("tools").join("clangd"))
                .into_iter()
                .flatten()
                .flatten()
            {
                dirs.push(e.path().join("bin"));
            }
            dirs.push(h.join(".local").join("go").join("bin"));
        }
    }
    if let Some(h) = super::home_dir() {
        dirs.push(h.join(".nimble").join("bin"));
        dirs.push(h.join(".local").join("bin"));
    }
    if cfg!(windows) {
        if let Some(p) = std::env::var_os("ProgramFiles").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(p).join("nodejs"));
        }
        if let Some(a) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(a).join("npm"));
        }
    }
    dirs
}

/// Gives the IDE the folders an installer just added to the saved `PATH`
/// (Windows), and the installers' usual folders.
pub fn refresh_path() -> bool {
    crate::sysenv::refresh_path(&install_dirs())
}

/// Program `name` as a step runs it: on the `PATH` (refreshed), else in
/// the installers' folders.
pub fn resolve_program(name: &str) -> Option<PathBuf> {
    refresh_path();
    super::find_on_path(name).or_else(|| resolve_in(name, &install_dirs()))
}

/// Program `name` in the first of `dirs` that has it (Windows: with `.exe`, `.cmd` or `.bat`).  This is how a tool
/// is found right after its installer ran, while the running IDE's `PATH` is still the old one.
pub fn resolve_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    dirs.iter()
        .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
}

// ---- running ---------------------------------------------------------------------

/// Runs the steps of installations (on a worker thread): the system's
/// programs, or a test's stand-in.
pub trait Runner: Send + Sync {
    /// Runs `step`, telling `report` each line it prints.
    fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String>;
    /// [`Runner::run`] that ends the step when `cancel` is set (PKG-12); a stand-in without
    /// processes just runs.
    fn run_cancelable(
        &self,
        step: &Step,
        report: &dyn Fn(String),
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        self.run(step, report)
    }
    /// After the steps, before the programs are looked for again: the
    /// system's runner gives the IDE the new `PATH` ([`refresh_path`]).
    fn refresh(&self) {}
}

/// The real thing: each step's program.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn refresh(&self) {
        refresh_path();
    }
    fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String> {
        self.run_cancelable(step, report, &std::sync::atomic::AtomicBool::new(false))
    }
    fn run_cancelable(
        &self,
        step: &Step,
        report: &dyn Fn(String),
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        match step.cmd {
            Cmd::Rustup => crate::toolchain::install_latest(report).map(|_| ()),
            Cmd::UserTool(key) => crate::sysdeps::userspace::install_while(key, report, &|| {
                !cancel.load(std::sync::atomic::Ordering::Relaxed)
            })
            .map(|_| ()),
            Cmd::Run(_) | Cmd::WebServers => {
                let argv: Vec<String> = match step.cmd {
                    Cmd::Run(argv) => argv.iter().map(|a| a.to_string()).collect(),
                    _ => std::iter::once("npm".to_string())
                        .chain(super::web_install::install_args())
                        .collect(),
                };
                let program = resolve_program(&argv[0]).ok_or_else(|| match argv[0].as_str() {
                    "opam" => "opam was not found. The OCaml tools install into an opam switch; an OCaml that was not installed with opam (a standalone compiler, for example) has none. Install opam (Tools > Set Up Languages > OCaml) or install these packages with your OCaml's own package manager.".to_string(),
                    other => format!("{other} was not found"),
                })?;
                let mut cmd = std::process::Command::new(&program);
                cmd.args(&argv[1..]);
                if let Some(h) = super::home_dir() {
                    cmd.current_dir(h);
                }
                let line = command_line(&argv.iter().map(String::as_str).collect::<Vec<_>>());
                // The failure names the command (a long script: its program only) and ends with what it printed.
                let result = crate::toolchain::run_while(
                    cmd,
                    if line.len() > 100 { &argv[0] } else { &line },
                    report,
                    &|| !cancel.load(std::sync::atomic::Ordering::Relaxed),
                );
                // winget says "already installed" / "no newer version" with a failing exit code: the program is there, which is all we want.
                match result {
                    Err(e)
                        if argv[0] == "winget"
                            && exit_code_of(&e).is_some_and(is_winget_benign) =>
                    {
                        report("winget: the package is already installed".to_string());
                        Ok(())
                    }
                    other => other,
                }
            }
        }
    }
}

/// Runs `steps` in order with `runner`, stopping at the first that fails.
pub fn run_steps(
    steps: &[Step],
    runner: &dyn Runner,
    report: &dyn Fn(String),
) -> Result<(), String> {
    run_steps_detailed(steps, runner, report).map_err(|f| f.error)
}

/// A step that failed: what the Messages pane shows and a retry needs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Failure {
    /// The recipe whose step failed (empty: not known).
    pub recipe: String,
    /// The step's command line, in full.
    pub command: String,
    /// The runner's message (names the command, the exit code and what it printed last).
    pub error: String,
    pub exit_code: Option<i64>,
    /// Everything the steps printed, from the start of the run.
    pub output: Vec<String>,
}

/// How many lines of the output the Messages pane shows.
pub const TAIL_LINES: usize = 20;

impl Failure {
    /// The last `n` lines of the output.
    pub fn tail(&self, n: usize) -> &[String] {
        &self.output[self.output.len().saturating_sub(n)..]
    }
    /// The command line cut to one readable line (a long script keeps its start).
    pub fn short_command(&self) -> String {
        let one: String = self
            .command
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if one.chars().count() > 160 {
            format!("{}...", one.chars().take(157).collect::<String>())
        } else {
            one
        }
    }
    /// What the user can do about the well-known causes.
    pub fn hint(&self) -> Option<String> {
        hint_for(
            &self.recipe,
            &format!("{}\n{}", self.error, self.output.join("\n")),
        )
    }
}

/// [`run_steps`] that keeps what a retry and the Messages pane need: the failing step, its exit code and the
/// whole output.
pub fn run_steps_detailed(
    steps: &[Step],
    runner: &dyn Runner,
    report: &dyn Fn(String),
) -> Result<(), Failure> {
    run_steps_cancelable(
        steps,
        runner,
        report,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

/// [`run_steps_detailed`] that stops, between steps and inside the running one, once `cancel`
/// is set: the failure's error is `canceled` and later steps do not run (PKG-12).
pub fn run_steps_cancelable(
    steps: &[Step],
    runner: &dyn Runner,
    report: &dyn Fn(String),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), Failure> {
    let seen = std::cell::RefCell::new(Vec::<String>::new());
    let tee = |line: String| {
        seen.borrow_mut().push(line.clone());
        report(line);
    };
    for step in steps {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Failure {
                recipe: step.recipe.to_string(),
                command: step.display(),
                exit_code: None,
                error: "canceled".into(),
                output: seen.into_inner(),
            });
        }
        tee(format!("> {}", step.display()));
        if let Err(error) = runner.run_cancelable(step, &tee, cancel) {
            return Err(Failure {
                recipe: step.recipe.to_string(),
                command: step.display(),
                exit_code: exit_code_of(&error),
                error,
                output: seen.into_inner(),
            });
        }
    }
    Ok(())
}

/// The exit code a runner's message names (`... failed (exit code: 2); ...`, `exit status: 1`, `exit code: 0x8a150061`).
pub fn exit_code_of(error: &str) -> Option<i64> {
    let after = ["exit code: ", "exit status: "]
        .iter()
        .find_map(|k| error.find(k).map(|i| &error[i + k.len()..]))?;
    let token: String = after
        .chars()
        .enumerate()
        .take_while(|(i, c)| c.is_ascii_alphanumeric() || (*i == 0 && *c == '-'))
        .map(|(_, c)| c)
        .collect();
    let code = match token.strip_prefix("0x") {
        Some(hex) => i64::from_str_radix(hex, 16).ok()?,
        None => token.parse::<i64>().ok()?,
    };
    // Windows reports 0x8A150061 as a large unsigned number or a negative one.
    Some(if code < 0 { code + (1 << 32) } else { code })
}

/// winget's "already installed" and "no applicable upgrade" exit codes.
fn is_winget_benign(code: i64) -> bool {
    matches!(code, 0x8A15_0061 | 0x8A15_002B | 0x8A15_010D | 0x8A15_010E)
}

/// What to do about a well-known failure, from the text of the error and the output (`None`: nothing specific).
pub fn hint_for(recipe: &str, text: &str) -> Option<String> {
    let t = text.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&[
        "already is an installed switch",
        "already an installed switch",
    ]) {
        return Some("An opam switch named default already exists (left by an earlier install). Retry keeps it and only adds what is missing; `opam switch list` shows the switches.".to_string());
    }
    if has(&["cygwin"])
        || (matches!(recipe, "opam" | "ocaml" | "ocaml-lsp" | "ocaml-tools")
            && has(&[
                "git: command not found",
                "git was not found",
                "no git",
                "git is required",
                "git not found",
            ]))
    {
        return Some("opam on Windows sets up its own Cygwin on first use and needs git (winget install --id Git.Git). Install git, close and reopen Final Forge, then Retry.".to_string());
    }
    if has(&[
        "could not resolve host",
        "unable to resolve",
        "name or service not known",
        "timed out",
        "timeout",
        "connection refused",
        "connection reset",
        "unable to connect",
        "network is unreachable",
        "temporary failure in name resolution",
        "certificate",
        "no internet",
        "download failed",
        "failed to download",
    ]) {
        return Some(
            "The download failed: check the internet connection (and a proxy or VPN), then Retry."
                .to_string(),
        );
    }
    if has(&[
        "access is denied",
        "permission denied",
        "eacces",
        "requires elevation",
        "run as administrator",
        "administrator privileges",
        "operation not permitted",
    ]) {
        return Some("A permission problem: close programs that use the install folder (antivirus, another installer), or run Final Forge as administrator once, then Retry.".to_string());
    }
    if has(&["no space left", "not enough space", "disk full"]) {
        return Some(
            "The disk is full: free some space (the install needs about 2 GB), then Retry."
                .to_string(),
        );
    }
    if has(&["was not found", "is not recognized", "command not found"]) {
        return Some("A program the install needs was not found. If an earlier step just installed it, restart Final Forge so it sees the new PATH, then Retry.".to_string());
    }
    None
}

/// The recipes a retry installs after `failed` recipe's step failed: that one and the ones after it in `plan` (the earlier
/// ones are done; the plan finds them installed).  Nothing known: all of them.
pub fn resume_from(plan: &Plan, failed: &str) -> Vec<&'static str> {
    let keys: Vec<&'static str> = plan.recipes.iter().map(|r| r.key).collect();
    match keys.iter().position(|k| *k == failed) {
        Some(i) => keys[i..].to_vec(),
        None => keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// PKG-12: a canceled installation stops and later steps do not run.
    #[test]
    fn a_canceled_installation_stops_and_skips_later_steps() {
        struct Blocking(AtomicUsize);
        impl Runner for Blocking {
            fn run(&self, _: &Step, _: &dyn Fn(String)) -> Result<(), String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
            fn run_cancelable(
                &self,
                _: &Step,
                _: &dyn Fn(String),
                cancel: &std::sync::atomic::AtomicBool,
            ) -> Result<(), String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                while !cancel.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err("canceled".into())
            }
        }
        let recipe = recipe("go").expect("recipe");
        let step = || Step {
            recipe: recipe.key,
            cmd: Cmd::Run(&["x"]),
        };
        let steps = [step(), step()];
        let runner = Blocking(AtomicUsize::new(0));
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let f = std::thread::scope(|s| {
            let h = s.spawn(|| run_steps_cancelable(&steps, &runner, &|_| {}, &cancel));
            std::thread::sleep(std::time::Duration::from_millis(50));
            cancel.store(true, Ordering::SeqCst);
            h.join().unwrap()
        })
        .expect_err("canceled");
        assert_eq!(f.error, "canceled");
        assert_eq!(
            runner.0.load(Ordering::SeqCst),
            1,
            "the second step must not run"
        );
    }

    /// PKG-11: no recipe pipes a download into a shell or an unpacker (a failed download
    /// would report success); Go and clangd on Linux are pinned user tools.
    #[test]
    fn no_install_recipe_pipes_a_download_into_a_shell_or_unpacker() {
        for r in RECIPES {
            for cmd in r.linux.iter().chain(r.macos).chain(r.windows) {
                if let Cmd::Run(args) = cmd {
                    let all = args.join(" ");
                    // A pipe into `sh`, `bash` or `tar` (`|| shasum` is not one).
                    let piped = all.split('|').skip(1).any(|seg| {
                        let w = seg.split_whitespace().next().unwrap_or("");
                        !seg.is_empty() && matches!(w, "sh" | "bash" | "tar")
                    });
                    assert!(!piped, "{}: {all}", r.key);
                }
            }
        }
        for k in ["go", "clangd"] {
            assert!(
                matches!(recipe(k).unwrap().linux, [Cmd::UserTool(t)] if *t == k),
                "{k}"
            );
        }
    }

    /// PKG-11: what the recipes download is checked against a published SHA-256, never piped
    /// straight into an unpacker.
    #[test]
    fn downloaded_install_binaries_are_checked_against_a_sha256() {
        for key in ["go", "clangd", "opam"] {
            let r = recipe(key).expect("recipe");
            for cmd in r.linux.iter().chain(r.windows) {
                let Cmd::Run(args) = cmd else { continue };
                let Some(script) = args.last().filter(|s| s.len() > 80) else {
                    continue;
                };
                assert!(!script.contains("| tar"), "{key}: {script}");
                assert!(
                    script.to_ascii_lowercase().contains("sha256")
                        || script.to_ascii_lowercase().contains("sha-256"),
                    "{key}: no checksum in {script}"
                );
                #[cfg(unix)]
                if args[0] == "sh" {
                    let ok = std::process::Command::new("sh")
                        .args(["-n", "-c", script])
                        .status()
                        .is_ok_and(|s| s.success());
                    assert!(ok, "{key}: shell syntax error");
                }
            }
        }
    }

    struct FlakyRunner {
        runs: AtomicUsize,
        fail_first: AtomicUsize,
    }

    impl Runner for FlakyRunner {
        fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            report(format!("running {}", step.recipe));
            if self.fail_first.load(Ordering::SeqCst) > 0 {
                self.fail_first.fetch_sub(1, Ordering::SeqCst);
                report("[ERROR] There already is an installed switch named default".to_string());
                return Err("opam failed (exit code: 2); it printed: [ERROR] There already is an installed switch named default".to_string());
            }
            Ok(())
        }
    }

    fn ocaml_steps() -> (Plan, Vec<Step>) {
        let p = plan(
            &[recipe("ocaml").unwrap()],
            &|k| k == "opam",
            Platform::Windows,
            &|_| true,
        );
        let steps = p.steps();
        (p, steps)
    }

    #[test]
    fn a_failed_install_keeps_the_command_the_exit_code_and_the_output_and_a_retry_succeeds() {
        let (p, steps) = ocaml_steps();
        let runner = FlakyRunner {
            runs: AtomicUsize::new(0),
            fail_first: AtomicUsize::new(1),
        };
        let lines = std::cell::RefCell::new(Vec::<String>::new());
        let report = |l: String| lines.borrow_mut().push(l);
        let f = run_steps_detailed(&steps, &runner, &report).expect_err("the first run fails");
        assert_eq!(f.recipe, "ocaml");
        assert_eq!(f.exit_code, Some(2));
        assert!(f.command.contains("opam switch create"), "{}", f.command);
        assert!(
            f.output
                .iter()
                .any(|l| l.contains("There already is an installed switch")),
            "{:?}",
            f.output
        );
        assert!(f.tail(20).len() <= 20 && !f.tail(1).is_empty());
        assert!(
            f.hint().unwrap().contains("already exists"),
            "{:?}",
            f.hint()
        );
        assert_eq!(
            f.output,
            *lines.borrow(),
            "what was reported is what was kept"
        );
        // The retry asks for the same recipe again, and now it works.
        assert_eq!(resume_from(&p, &f.recipe), vec!["ocaml"]);
        assert!(run_steps_detailed(&steps, &runner, &report).is_ok());
        assert_eq!(run_steps(&steps, &runner, &report), Ok(()));
    }

    #[test]
    fn a_retry_resumes_at_the_failed_recipe() {
        let p = plan(
            &[recipe("ocaml-lsp").unwrap()],
            &|_| false,
            Platform::Windows,
            &|_| true,
        );
        let keys: Vec<&str> = p.recipes.iter().map(|r| r.key).collect();
        assert_eq!(keys, ["opam", "ocaml", "ocaml-lsp"]);
        assert_eq!(resume_from(&p, "ocaml"), ["ocaml", "ocaml-lsp"]);
        assert_eq!(resume_from(&p, ""), ["opam", "ocaml", "ocaml-lsp"]);
    }

    #[test]
    fn exit_codes_and_hints_are_read_from_the_messages() {
        assert_eq!(
            exit_code_of("opam failed (exit code: 2); it printed: x"),
            Some(2)
        );
        assert_eq!(exit_code_of("tar failed (exit status: 1)"), Some(1));
        assert_eq!(
            exit_code_of("winget failed (exit code: 0x8a150061)"),
            Some(0x8A15_0061)
        );
        assert_eq!(
            exit_code_of("winget failed (exit code: -1978335135)"),
            Some(0x8A15_0061)
        );
        assert!(is_winget_benign(0x8A15_0061));
        assert_eq!(exit_code_of("could not run x: nope"), None);
        assert!(
            hint_for("opam", "fatal: Cygwin setup failed")
                .unwrap()
                .contains("git")
        );
        assert!(
            hint_for("ocaml", "curl: (6) Could not resolve host: github.com")
                .unwrap()
                .contains("internet")
        );
        assert!(
            hint_for("zig", "Access is denied.")
                .unwrap()
                .contains("permission")
        );
        assert!(hint_for("zig", "all fine").is_none());
    }

    /// Right after an installer ran the running process has the old PATH: a program is found in the folders installers use.
    #[test]
    fn a_program_is_found_in_the_installers_folders_not_on_the_path() {
        let base = std::env::temp_dir().join(format!("rs-resolve-in-{}", std::process::id()));
        let (opam_bin, switch_bin) = (
            base.join("Programs").join("opam").join("bin"),
            base.join(".opam").join("default").join("bin"),
        );
        std::fs::create_dir_all(&opam_bin).unwrap();
        std::fs::create_dir_all(&switch_bin).unwrap();
        let file = |dir: &PathBuf, name: &str| {
            let p = dir.join(format!("{name}{}", if cfg!(windows) { ".exe" } else { "" }));
            std::fs::write(&p, "").unwrap();
            p
        };
        let (opam, dune) = (
            file(&opam_bin, "opam-test-prog"),
            file(&switch_bin, "dune-test-prog"),
        );
        let dirs = vec![base.join("missing"), opam_bin, switch_bin];
        assert_eq!(resolve_in("opam-test-prog", &dirs), Some(opam));
        assert_eq!(resolve_in("dune-test-prog", &dirs), Some(dune));
        assert_eq!(resolve_in("nothing-test-prog", &dirs), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Installing OCaml again (or after an install that stopped half way) must not fail on "There already is an installed switch named default".
    #[test]
    fn the_ocaml_install_never_creates_a_switch_that_exists() {
        for script in [OCAML_SWITCH_SCRIPT, OCAML_SWITCH_SCRIPT_WINDOWS] {
            let create = script
                .find("switch create")
                .expect("creates the switch when it is missing");
            let guard = script
                .find("switch list")
                .expect("asks which switches exist");
            assert!(guard < create, "the list comes before the create: {script}");
            assert!(script.contains("dune"), "{script}");
        }
        // The Windows recipe runs the guarded script, not a bare `opam switch create`.
        let r = recipe("ocaml").expect("the ocaml recipe");
        for step in r.windows {
            if let Cmd::Run(argv) = step {
                assert!(!argv.starts_with(&["opam", "switch", "create"]), "{argv:?}");
            }
        }
        assert!(r.windows.iter().any(
            |s| matches!(s, Cmd::Run(argv) if argv.last() == Some(&OCAML_SWITCH_SCRIPT_WINDOWS))
        ));
    }
}
