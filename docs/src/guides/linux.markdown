# Final Forge on Linux

Final Forge runs on Debian, Ubuntu and their relatives (apt), Fedora and the Red Hat family (dnf), Arch and
Manjaro (pacman) and openSUSE (zypper), on GNOME and KDE Plasma, under Wayland and X11. Alpine (apk) is
recognized by the install service; the IDE itself is built for glibc systems.

## Install

Pick one; all five contain the same files.

| Package | Install | Remove |
|---|---|---|
| Portable archive `final-forge-<version>-linux-x86_64.tar.gz` | unpack, run `bin/final-forge`; or `./install.sh` to copy it to `~/.local` | delete the folder |
| Debian, Ubuntu: `final-forge_<version>_amd64.deb` | `sudo apt install ./final-forge_<version>_amd64.deb` | `sudo apt remove final-forge` |
| Fedora, RHEL family: `final-forge-<version>-1.x86_64.rpm` | `sudo dnf install ./final-forge-<version>-1.x86_64.rpm` | `sudo dnf remove final-forge` |
| Arch: `PKGBUILD` (builds from the release archive) | `makepkg -si` in the folder with the PKGBUILD and the archive | `sudo pacman -R final-forge` |
| Any distribution: `FinalForge-<version>-x86_64.AppImage` | `chmod +x FinalForge-<version>-x86_64.AppImage`, then run it (`--appimage-extract-and-run` when FUSE is missing); needs GTK 3 from the distribution | delete the file |

The packages put the program in `/usr/bin`, CCL's source and the prebuilt design libraries in
`/usr/lib/final-forge`, and the desktop file, icons, MIME types (`.rfm`, `.crawform`) and the HTML help in
`/usr/share`. The IDE finds its own files relative to the program, so the portable archive works from any folder.

The AppImage does not bundle GTK 3. The IDE loads GTK at run time with `dlopen` (so does the optional Qt backend),
and a bundled GTK would also need its schemas, icon themes, pixbuf loaders and input methods to match the host's
desktop; the AppImage therefore uses the GTK 3 of the distribution (the table below) and `AppRun` prints which
package to install when it is missing. The IDE's Skia widgetset, which needs no GTK, is not part of the IDE's build
yet.

## Building Linux packages from Windows

The `.deb`, `.rpm` and AppImage (and, when asked, the portable archive and the Arch package) are made on a Linux
build server by `scripts/package-linux.sh`, and `scripts\build-linux-packages.ps1` drives that from Windows: it sends
the source to the server, builds there, brings the packages back to `dist\linux` and checks them.

**Once:** you need OpenSSH on Windows (`ssh`, `scp`: part of Windows 10 and 11) and a key the server accepts without
a prompt. Add the server to `%USERPROFILE%\.ssh\config`:

```
Host dn1
    HostName <address or DNS name of the build server>
    User <your user name on it>
    IdentityFile ~/.ssh/id_ed25519
```

and check that `ssh -o BatchMode=yes dn1 true` prints nothing and succeeds. Without such an entry, name the machine
with `-BuildHost user@address` (and `-Port`, `-IdentityFile`, `-SshConfig` or `-SshOptions` as needed, or set
`FINAL_FORGE_BUILD_HOST`). The server needs the Rust toolchain, `dpkg-deb` and rootless `podman` (for the `.rpm`);
`rsync` is optional on both ends.

**Build:**

```
build-linux-packages                                  (deb, rpm, AppImage from the folder next to this one)
build-linux-packages -Only appimage                   (just the AppImage)
build-linux-packages -Only deb,rpm,appimage,tar,arch  (everything)
build-linux-packages -NoSync -NoBuild                 (package the server's last release build again)
build-linux-packages -DryRun                          (print every command, run nothing)
```

(`scripts\build-linux-packages.cmd` runs `scripts\build-linux-packages.ps1`; every option is
described in the header of the script.) The steps are `connect`, `sync`, `build`, `fetch` and `verify`; a failure
names the step and the command that continues from it, and the exit code of the remote build is the script's.

- **Sync:** `rsync` when there is one on the PATH (or in WSL), otherwise `tar` over ssh that sends only the files
  that changed since the last sync (a manifest is kept in `%LOCALAPPDATA%\FinalForge\linux-sync`; a sync without
  changes sends nothing). Build output and tool folders (`target*`, `.git`, `node_modules`, `dist`, `docs\out`,
  `installer\stage`, `.craw`, `.forge`, `*.apk`, `*.log`) are not sent, and files deleted here are deleted on the
  server. The server's `target-linux-release` folder is kept between runs, so builds are incremental.
- **Output** in `dist\linux`: `final-forge_<version>_amd64.deb`, `final-forge-<version>-1.x86_64.rpm`,
  `FinalForge-<version>-x86_64.AppImage`, `SHA256SUMS` (checked against the server's `sha256sum`) and
  `build-linux-packages.log`. The script checks each file on Windows: the size, the `.deb`'s `ar` members, the
  `.rpm` signature `ED AB EE DB`, and the AppImage's ELF header with the `AI` marker at offset 8.
- **AppImage tool:** `appimagetool` is taken from `$APPIMAGETOOL`, the server's `PATH`, or downloaded once into
  `~/.cache/final-forge` (run with `--appimage-extract-and-run`, so FUSE is not needed). A server without internet
  access needs `appimagetool-x86_64.AppImage` copied there and `APPIMAGETOOL=<path>` set in its environment.

## What it needs

At run time the IDE needs only **GTK 3**:

| Distribution | Package |
|---|---|
| Debian 13, Ubuntu 24.04 and later | `libgtk-3-0t64` (older releases: `libgtk-3-0`) |
| Fedora, RHEL, Rocky, Alma | `gtk3` |
| Arch, Manjaro, EndeavourOS | `gtk3` |
| openSUSE | `libgtk-3-0` |

The `.deb`, `.rpm` and the PKGBUILD depend on it. Without GTK 3 the IDE says which package to install for your
distribution (it shows the message in a window when it was started from the application menu) and, in a build that
includes the Qt backend with Qt 6 installed, falls back to it (`--widgetset=qt`).

Everything else is needed only for what you do with it. **Tools > Check Dependencies** (also **Help > Check
System**) lists what is there and what is not, with the reason each tool matters:

| What | Debian, Ubuntu | Fedora | Arch |
|---|---|---|---|
| C and C++ compiler, make | `build-essential` | `gcc gcc-c++ make` | `base-devel` |
| CMake, Ninja | `cmake ninja-build` | `cmake ninja-build` | `cmake ninja` |
| pkg-config | `pkgconf` | `pkgconf-pkg-config` | `pkgconf` |
| GDB, LLDB | `gdb lldb` | `gdb lldb` | `gdb lldb` |
| clang, clangd | `clang clangd` | `clang clang-tools-extra` | `clang` (includes clangd) |
| Git, Git LFS | `git git-lfs` | `git git-lfs` | `git git-lfs` |
| Python, venv, pip | `python3 python3-venv python3-pip` | `python3 python3-pip` | `python python-pip` |
| Go | `golang-go` | `golang` | `go` |
| Node.js and npm | `nodejs npm` | `nodejs npm` | `nodejs npm` |
| Zig | not packaged: home folder | `zig` | `zig` |
| Nim | not packaged: home folder | not packaged: home folder | `nim` |
| Rust | rustup, in your home folder | rustup, in your home folder | rustup, in your home folder |
| Qt 6 (optional backend) | `libqt6widgets6` | `qt6-qtbase-gui` | `qt6-base` |
| Monospace font with ligatures | `fonts-firacode` | `fira-code-fonts` | `ttf-fira-code` |
| Valgrind, perf | `valgrind linux-perf` | `valgrind perf` | `valgrind perf` |

Rust is never taken from the distribution: rustup installs the toolchain in `~/.rustup` and `~/.cargo`.
Component packages (data, Python, Net, Charts) are built with cargo the first time they are used; a machine without
a Rust toolchain is offered rustup (and the C compiler) by the install service at that moment. The design-time
libraries of the Net and Charts packages ship prebuilt in the packages made with `--design-libs`.

## Install missing tools

One dialog serves every place that needs a tool: the C++ toolchain message, **Tools > Install C Compiler for
Nim**, a Python project without `venv`, the first build of a component package and **Tools > Check Dependencies**.
It looks for each tool (a program on the `PATH`, a library file, a probe such as `python3 -c "import venv"`), shows
what is missing, the exact command and, when the package manager can tell, how much it downloads, and offers:

* **Install (administrator)**: one command with the right privilege. When a graphical session and `pkexec` exist,
  your desktop (GNOME or KDE) shows its own password prompt, and the output streams into the dialog and then the
  Output pane. Otherwise `sudo` runs in the Terminal pane and you type the password into the real prompt. Final
  Forge never sees or stores a password. The command is non-interactive (`apt-get install -y` with
  `DEBIAN_FRONTEND=noninteractive`, `dnf install -y`, `pacman -S --needed --noconfirm`, `zypper -n install`); apt's
  package lists are updated in the same command when they are older than a day. Arch is never given `pacman -Sy`
  alone, which could leave the system half upgraded: if a package is not found, run `sudo pacman -Syu` first.
  If another program holds the package manager's lock (software updates, PackageKit, unattended-upgrades) the
  dialog says so and you press Install again later.
* **Install in my home folder**: the tools that have a user-space installer (rustup, Go, clangd, CMake, Ninja, Zig,
  Node.js, Nim, Qt through aqtinstall) go under `~/.local/share/final-forge/tools`; the IDE adds them to its own
  search path, not to your shell profile.
* **Copy the command**: for a terminal of your choice.

Nothing runs before you click the button that names it. The method you used last is the default button next time.

### Immutable and declarative systems

On Fedora Silverblue, Kinoite, Bazzite, SteamOS, openSUSE MicroOS and NixOS the IDE does not try to layer packages.
It says so and suggests a toolbox or distrobox container (start Final Forge inside it and the install service works as on a
normal system) or **Install in my home folder**.

### From a script

`final-forge --sysdeps` prints the system and the status of every tool; `final-forge --sysdeps cmake gdb` prints
the plan for those that are missing; add `--size` for the dry-run sizes, `--run` to run the command.

## Desktops

| | GNOME | KDE Plasma |
|---|---|---|
| Dark and light (**Follow System**) | `org.freedesktop.appearance color-scheme` (portal), then gsettings | `kdeglobals` (color scheme and window color) |
| File dialogs | GTK's | KDE's through the portal: `GTK_USE_PORTAL=1` is set automatically when `xdg-desktop-portal-kde` is installed and you have not set it yourself |
| Tray icon | the IDE has none, nothing to install | the IDE has none |
| Window decorations | GTK client-side decorations | server-side by KWin |

The window's application id is the program name `final-forge`, which matches `final-forge.desktop` and its
`StartupWMClass`, so the taskbar shows the icon on Wayland and X11.

## Troubleshooting

**"The GTK 3 runtime is not installed"**: install the package in the table above.

**The window is blurry or too small on a fractional-scale Wayland display**: GTK 3 scales by whole numbers. Set
`GDK_SCALE=2` and `GDK_DPI_SCALE=0.75` for 150 %, or start with `GDK_BACKEND=x11` to let XWayland scale it (see
[High DPI and scaling](dpi.markdown)).

**Follow System does not follow**: GNOME needs the `xdg-desktop-portal` service (installed by default) or
`gsettings`; on KDE choose a color scheme in System Settings so that `~/.config/kdeglobals` is written. Other
desktops: set the GTK theme (`GTK_THEME=Adwaita:dark` forces dark).

**The KDE file dialog looks like GTK's**: install `xdg-desktop-portal-kde` (it provides the KDE dialog) and log in again.

**Install (administrator) does nothing visible**: no polkit agent runs in your session (some window-manager-only
setups); the dialog then uses `sudo` in the Terminal pane, or copy the command.

**"Another program is using the package manager"**: PackageKit or an update is running; wait a minute and press
Install again.

**Python projects: "ensurepip is not available" / no `venv`**: Debian and Ubuntu split it out; install
`python3-venv` from the dialog.

**Rust is missing**: the install service installs rustup in your home folder; open a new terminal afterwards if you
use `cargo` outside the IDE (`source ~/.cargo/env`).
