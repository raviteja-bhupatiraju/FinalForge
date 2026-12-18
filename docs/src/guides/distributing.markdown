# Distributing your app

When your program is ready, **Project > Deployment (Build Installer)...**
turns it into files your users can install: a setup program for Windows,
packages for the Linux distributions, and an AppImage that runs on any
Linux. One set of settings, kept in the project, describes all of them.

| Output | File | Made with |
|---|---|---|
| Windows setup | `name-1.2.0-setup.exe` | [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) |
| Windows Installer | `name-1.2.0-x64.msi` | [WiX Toolset 5](https://wixtoolset.org) (`wix`), optional |
| Portable Windows | `name-1.2.0-windows-x64.zip` | Final Forge itself, always available |
| Debian, Ubuntu | `name_1.2.0_amd64.deb` | `dpkg-deb`, or Final Forge itself |
| Fedora, openSUSE | `name-1.2.0-1.x86_64.rpm` | `rpmbuild`, or Final Forge itself |
| Any Linux | `Name-1.2.0-x86_64.AppImage` | `appimagetool` |
| Alpine | `name-1.2.0-r0.apk` | Final Forge itself, the program built inside Alpine (an `APKBUILD` is written too) |

On Windows the Linux outputs are built in **WSL**: Final Forge builds the
program inside your distribution with its own cargo (or nimble, zig, uv)
and packages it there. See [Building in WSL](wsl.markdown) for setting
WSL up. On Linux everything Linux runs directly; the Windows outputs need
Windows.

Everything is written to the project's `target\installer` folder, which
opens when the build ends.

## The Deployment dialog

The dialog has six tabs. An empty box shows, in gray, the value it will
take from the project, so a new project builds without any setting.

- **General**: the application name, version, publisher, website,
  description and program name; the icons (`.ico` for Windows, a 256x256
  `.png` for Linux); the license file (shown for agreement by the Windows
  setup, installed as the copyright file on Linux); and the outputs to
  build, each with a note saying how it will be made here, or what is
  missing.
- **Files**: extra files and folders that go with the program, by path or
  glob (`assets/**/*.png`, `README.md`, `data` for a whole folder), each
  with the folder it goes to.
- **Shortcuts**: the installation folder (Inno Setup's terms, such as
  `{autopf}\My App`), a Start menu entry, a desktop icon, and whether the
  program starts when setup finishes.
- **Associations**: the file types the program opens (`.todo`), with a
  description and, for Linux, a MIME type.
- **Windows**: for the current user (no administrator rights, the
  default), for all users, or ask during setup; the architecture; the
  installer's GUID (kept, so a new version upgrades the old one); the GTK
  runtime for GTK programs; a signing command; a custom build command.
- **Linux**: the WSL distribution; the package name, maintainer, section
  and menu categories; extra dependencies per family (`.deb`, `.rpm`,
  `.apk`); the menu entry, a terminal program, AppStream metadata; a
  signing command; a custom build command.

Problems are listed under the tabs as they appear ("General > Version:
...") and an error disables the Build buttons. **Save** writes the
settings; **Build** builds the output chosen in the box beside it;
**Build All Ticked** builds every ticked output. Progress and errors go
to the **Messages** pane. The dialog is keyboard friendly: <kbd>Ctrl</kbd>+<kbd>Tab</kbd>
moves between tabs and every label's underlined letter jumps to its box.

## Where the settings are kept

| Project | Settings |
|---|---|
| Rust | `[package.metadata.rust-studio.installer]` in `Cargo.toml` |
| Python | `[tool.rust-studio.installer]` in `pyproject.toml` |
| Nim, Zig, others | `rust-studio-installer.toml` in the project folder |

Only the installer table is rewritten when you save; the rest of the
manifest, comments included, stays as it was. A Rust example:

```toml
[package.metadata.rust-studio.installer]
publisher = "Example Ltd"
license-file = "LICENSE"
icon = "icon.ico"
icon-png = "icon.png"
desktop-shortcut = true
targets = ["inno", "zip", "deb", "rpm", "app-image", "apk"]

[[package.metadata.rust-studio.installer.files]]
source = "assets/**/*.png"
dest = "assets"

[[package.metadata.rust-studio.installer.associations]]
extension = ".todo"
description = "Todo list"

[package.metadata.rust-studio.installer.linux]
maintainer = "Ada Lovelace <ada@example.com>"
categories = ["Office"]
appstream = true

[package.metadata.rust-studio.installer.linux.depends]
deb = ["libsqlite3-0"]
```

Name, version, description, authors, license and homepage come from the
manifest when the settings leave them empty. CCL programs depend on GTK 3
on Linux, so `libgtk-3-0`, `gtk3` and `gtk+3.0` are added to the
packages' dependencies unless you tick **No default dependencies**.

## What gets built

**Windows.** Final Forge builds the release (`cargo build --release`,
`nimble build -d:release`, `zig build -Doptimize=ReleaseSafe`, or
PyInstaller through `uv` for Python), then writes
`target\installer\windows\<name>.iss` and compiles it with `ISCC.exe`.
The setup installs per user by default (into
`%LOCALAPPDATA%\Programs`, its Start menu entry under `%APPDATA%`),
registers the file associations, offers the desktop icon and uninstalls
cleanly, associations included. The `.msi` (from `<name>.wxs`) does the
same with Windows Installer. The `.zip` holds a folder with the program,
its files and its license.

**Linux.** Final Forge writes, under `target\installer\linux`:

- `root/`: the files every package installs (the program in `/usr/bin`, the
  menu entry `<app-id>.desktop`, the icon, the MIME types, AppStream
  metadata, the extra files in `/usr/share/<package>`);
- `debian/control` and the maintainer scripts, `<package>.spec`,
  `APKBUILD`, and the AppImage's `AppRun`;
- `build-linux.sh`, which builds the program and each package:
  `bash build-linux.sh build deb rpm appimage`. You can run it yourself
  in Linux.

The script copies the tree to a Linux temporary folder first, so files on
a Windows drive still get the right owners and modes. When `dpkg-deb` or
`rpmbuild` is missing, Final Forge writes the `.deb` or `.rpm` itself
from the same files. The AppImage is made with `appimagetool`; WSL has no
FUSE, so it runs with `APPIMAGE_EXTRACT_AND_RUN=1`. The `.apk` is
written by Final Forge (unsigned: install it with `apk add
--allow-untrusted`).

### The Alpine build environment

Alpine uses musl, not glibc, so the program the other Linux packages
carry does not start there. For a Rust program the `.apk` gets its own
build, made inside Alpine: two more steps of `build-linux.sh`,
`alpine_env` and `build_apk`.

- `alpine_env` prepares the **Alpine build environment** the first time:
  it downloads the latest stable Alpine minirootfs (about 4 MB, checked
  against its SHA-256), unpacks it, installs `build-base pkgconf
  gtk+3.0-dev rustup` with Alpine's `apk`, and the current stable Rust
  with rustup. Later builds reuse it and only update Rust.
- `build_apk` runs `cargo build --release` in it, against Alpine's musl,
  linked dynamically so that the program loads Alpine's own GTK. The
  project's top folder (`/mnt` in WSL, `/home` on Linux) is bound at the
  same path, so path dependencies outside the project are found.

The environment is entered with `unshare` (a user namespace), so it needs
neither root nor `sudo`, nothing is mounted once it ends, and every file
in it belongs to you. It needs `unshare` (util-linux) and `curl` on the
Linux side, but not cargo: it has its own Rust. The `.apk` depends on
`gtk+3.0` and `libgcc` (Rust's unwinder).

It lives in **`~/.cache/final-forge/alpine`** (set `FINAL_FORGE_ALPINE`
to move it): the Alpine root with its packages and Rust (about 1.7 GB),
cargo's downloads, and the build files of each project under
`root/build/<project>` (about 70 MB for a sample). It is a cache:
delete the folder to reclaim the space or to start afresh (`rm -rf
~/.cache/final-forge/alpine`, no `sudo` needed); the next `.apk` build
makes it again, which takes a minute or two with a fast connection.

## The tools, and how to get them

When an output needs a tool that is missing, the dialog's note says so
and Final Forge offers to install it, showing the exact command first:

| Tool | Installed with |
|---|---|
| Inno Setup | `winget install --id JRSoftware.InnoSetup --scope user` (no administrator rights) |
| WiX | `dotnet tool install --global wix --version 5.0.2` (needs the .NET SDK) |
| appimagetool | downloaded to `~/.local/bin` in WSL (no `sudo`) |
| dpkg-deb, rpmbuild | the distribution's package manager (`sudo pacman -S dpkg rpm-tools`, `sudo apt-get install dpkg-dev rpm`, `sudo dnf install dpkg rpm-build`) |

WiX 6 and later refuse to build until you accept their maintenance-fee
license, so Final Forge installs WiX 5; a later WiX works too once you
have accepted it. When `sudo` asks for a password, Final Forge shows the
command so you can run it in the **Terminal** pane.

## Signing

The signing commands run after each build, `{file}` replaced by the
file's path:

```toml
[package.metadata.rust-studio.installer.signing]
windows = "signtool sign /a /fd sha256 /tr http://timestamp.digicert.com /td sha256 {file}"
linux = "rpm --addsign {file}"
```

The Windows command signs the program first, then the setup and the
`.msi`. Settings are saved in the project, so never put a password in
them: let the command read it from an environment variable (`%PFX_PASS%`,
`$GPG_PASSPHRASE`). Final Forge refuses a command that looks like it
holds one.

## The assistant

The AI assistant (and other agents over MCP) can do the same:
`get_installer_settings` shows the settings, their defaults and what can
be built here; `set_installer_settings` changes them (checked, then
saved); `build_installer` builds the chosen outputs and answers with the
files made and their sizes.

## Things to know

- **Alpine uses musl.** A Rust program's `.apk` is built in the Alpine
  build environment (above). Nim, Zig and Python programs, and a custom
  Linux build command, put the glibc program in the `.apk`, which does
  not start on Alpine (the dialog warns): build those on Alpine with
  `abuild` and the `APKBUILD` provided, or give a build command that
  makes a musl program. **Alpine Rust target** cross-compiles with the
  Linux side's own cargo instead of using the environment; GTK programs
  need the build inside Alpine (a static musl program cannot load GTK).
- **Unsigned packages.** rpm 6 refuses unsigned packages unless
  `--nosignature` is given; sign them with the Linux signing command for
  distribution.
- **One architecture per build.** Linux packages are built for the WSL
  distribution's architecture (x86_64 normally).
- **GTK on Windows.** A program using the GTK widgetset on Windows needs
  the GTK runtime: fetch it first with **Project > Fetch GTK Runtime**,
  and the setup and the `.zip` carry it in a `gtk` folder.
