# Final Forge with Nix

The repository is a Nix flake. It builds Final Forge as a Nix package for Linux (`x86_64-linux` and `aarch64-linux`),
with GTK 3 and the other libraries the IDE loads at run time on the program's library path, so it runs the same on
NixOS and on any distribution with Nix installed. Nix is not needed for the other install methods in
[Final Forge on Linux](linux.markdown).

## Run it

You need Nix with the `nix-command` and `flakes` features. Without them, add
`--extra-experimental-features 'nix-command flakes'` to the commands below.

```sh
nix run .            # the IDE
nix run .#tui        # the IDE in a terminal
nix build .          # ./result/bin/final-forge
nix develop          # a shell with Rust, the build tools and the libraries to work on this repository
```

The first build compiles the whole workspace with the release profile of `Cargo.toml` (fat LTO, one code
generation unit), which takes a long time. For quick turns use `nix build .#fast` (thin LTO, 16 code generation
units).

## What is in the package

| Path in the package | Contents |
|---|---|
| `bin/final-forge`, `bin/final-forge-tui` | the IDE (GTK and terminal widgetsets) and the terminal launcher; `final-forge` is wrapped for GTK |
| `bin/ccl-bindgen`, `lib/libccl.so`, `lib/libccl.a`, `include/ccl` | CCL's C ABI, for programs in other languages |
| `lib/final-forge/ccl` | CCL's source and the samples: what every program the IDE builds depends on |
| `lib/final-forge/libccl_data.so` | the data package (SQLite, PostgreSQL, MySQL) |
| `lib/final-forge/libccl_design_ccl_net.so`, `...charts.so` | the design-time libraries of the Net and Charts packages |
| `share/doc/final-forge` | the HTML help, `README.md`, `LICENSE-MIT`, `THIRD-PARTY-NOTICES.txt` |
| `share/applications`, `share/icons`, `share/mime` | the desktop entries (the second one starts the terminal IDE), icons, `.rfm` and `.crawform` types |

The IDE finds `lib/final-forge` and `share/doc/final-forge/html` relative to its program, as in the `.deb`, so no
environment variables are needed.

## Toolchains

The IDE runs the tools you have: `cargo`, `rustc`, `rust-analyzer`, a debugger, `sqlite3`. The package does not
contain them. Only `git` is appended to the end of the wrapper's `PATH`, so your own tools always win. The help opens in the
browser through the host's `xdg-open`. `nix build .#with-toolchain` appends `cargo`, `rustc`, `rust-analyzer`, `gdb`,
`sqlite` and `xdg-utils` the same way, for a machine that has none. To use it from a configuration, call the package with `extraPath`:

```nix
final-forge.packages.${system}.default.override { extraPath = [ pkgs.cargo pkgs.rustc ]; }
```

## The build script

`scripts/build-nix-package.sh` wraps the commands above:

```sh
scripts/build-nix-package.sh                              # build the package, link ./result
scripts/build-nix-package.sh --profile fast --check       # quick build, then start-up check
scripts/build-nix-package.sh --dev-shell                  # also build the development shell
scripts/build-nix-package.sh --update                     # update flake.lock first
scripts/build-nix-package.sh --no-link --cache ssh-ng://store.example   # copy the closure to another store
scripts/build-nix-package.sh --bundle                     # export the closure to dist/nix/*.nar
scripts/build-nix-package.sh --remote dn1 --profile fast  # build on another machine over ssh
```

It checks that `nix` is there and that flakes are enabled, makes a clean copy of the sources (without `target`,
`dist` and the other build folders), builds, and prints the result path, its size and the closure size
(`nix path-info -Sh`). It exits non-zero when a step fails. `--help` lists every option.

The Rust dependencies come from the `Cargo.lock` files, so there is no vendor hash to maintain. The Charts design
library is built from the workspace lock, because the lock file of the Charts package is behind.

## Limits

- Only Linux. The macOS build of the IDE has not been tested, so the flake does not offer it.
- The IDE loads GTK 3, X11 and Wayland libraries with `dlopen`. The wrapper puts them on `LD_LIBRARY_PATH`; on a
  non-NixOS host, OpenGL and Vulkan drivers come from the host (for example through `nixGL`), not from the package.
- The Skia widgetset is not part of the build yet, as in the other Linux packages.
- The prebuilt C ABI runtime for Nim, Zig and Go projects (`ccl-runtime`) is not staged. The IDE builds it on first use
  with the toolchain on your `PATH`.
