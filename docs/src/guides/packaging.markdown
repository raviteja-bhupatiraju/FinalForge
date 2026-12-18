# Packaging and installers

Installers are made with **Project > Deployment (Build Installer)...**:
a Windows setup (Inno Setup), an optional `.msi`, a portable `.zip`, and
the Linux `.deb`, `.rpm`, AppImage and Alpine `.apk` (built in WSL on
Windows). See [Distributing your app](distributing.markdown) for the
dialog, the settings kept in the project, the tools and signing.

## Without an installer

A CCL program is a single `.exe` that links CCL statically. Build the
release (**Debug / Release** box set to **Release**, then
<kbd>Ctrl</kbd>+<kbd>F9</kbd>) and copy `target\release\<name>.exe`
wherever you like. A program whose forms use SQLite has the
engine linked in.

## Final Forge's own Linux packages

Final Forge itself is packaged for Linux by `scripts/package-linux.sh` on a Linux build server (`.deb`, `.rpm`,
AppImage, portable archive, Arch package). From Windows, `installeruild-linux-packages.ps1` sends the source to
the server (`rsync`, or a `tar` stream that sends only changed files), builds there, and copies the packages and a
`SHA256SUMS` file back to `dist\linux`:

```
installeruild-linux-packages.ps1 -BuildHost dn1               (deb, rpm, AppImage)
installeruild-linux-packages.ps1 -Only appimage -NoBuild      (repackage the last release build)
installeruild-linux-packages.ps1 -DryRun                      (print the commands)
```

It needs an ssh key the server accepts without a prompt and a `Host dn1` entry in `%USERPROFILE%\.ssh\config`
(or `-BuildHost user@address`). The AppImage uses the distribution's GTK 3. The prerequisites, the options and the
outputs are in [Final Forge on Linux](linux.markdown).
