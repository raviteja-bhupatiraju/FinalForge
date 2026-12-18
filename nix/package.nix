# Final Forge as a Nix package: the IDE and its terminal launcher, the data and design libraries, CCL's source (what
# every program the IDE builds depends on), the offline help, desktop entries and icons.  The layout is the one the
# Linux packages (scripts/package-linux.sh) use, because the IDE finds its files relative to its executable:
#
#   bin/final-forge, bin/final-forge-tui, bin/ccl-bindgen
#   lib/final-forge/{ccl/, libccl_data.so, libccl_design_ccl_*.so}      (crates/forge-kit/src/sysdeps: bundle_dirs)
#   lib/libccl.so, lib/libccl.a, include/ccl/*.h                        CCL's C ABI (bindings/capi)
#   share/doc/final-forge/{html/, README.md, LICENSE-MIT, THIRD-PARTY-NOTICES.txt}
#   share/{applications,icons,mime}/...
#
# `profile = "ship"` is the release profile of Cargo.toml (fat LTO, one codegen unit; slow), "fast" is thin LTO with
# 16 codegen units for iterating.  Toolchains are never bundled: `extraPath` puts packages on the END of the wrapper's
# PATH (the user's own cargo, rustc, gdb... win).
{
  lib,
  stdenv,
  pkg-config,
  rustPlatform,
  makeWrapper,
  wrapGAppsHook3,
  gtk3,
  zstd,
  openssl,
  sqlite,
  glib,
  cairo,
  pango,
  gdk-pixbuf,
  atk,
  harfbuzz,
  fontconfig,
  freetype,
  libxkbcommon,
  wayland,
  libx11,
  libxcursor,
  libxi,
  libxrandr,
  libxcb,
  libxext,
  libxrender,
  libxfixes,
  libxinerama,
  libglvnd,
  vulkan-loader,
  adwaita-icon-theme,
  gsettings-desktop-schemas,
  shared-mime-info,
  gitMinimal,
  profile ? "ship",
  extraPath ? [ ],
}:

let
  version = (lib.importTOML ../crates/final-forge/Cargo.toml).package.version;
  root = ../.;

  # The repository without build output and tool folders (a checkout that was built in has gigabytes of those).
  clean = lib.cleanSourceWith {
    src = root;
    name = "final-forge-source";
    filter =
      path: type:
      let
        rel = lib.removePrefix (toString root + "/") (toString path);
        base = baseNameOf path;
      in
      lib.cleanSourceFilter path type
      && builtins.match "(target[^/]*|dist[^/]*|result[^/]*|\\.craw|\\.forge|docs/out)(/.*)?" rel == null
      && !(builtins.elem base [
        "node_modules"
        "zig-out"
        ".zig-cache"
        "nimcache"
        "__pycache__"
      ])
      && !(base == "target" && builtins.pathExists (dirOf path + "/Cargo.toml"));
  };

  # What the Rust crates compile from: an edit of the Nix files, the installer scripts, the guides or the README must not
  # rebuild them.  The one guide the IDE includes (docs/src/guides/mcp.markdown) stays.
  src = lib.cleanSourceWith {
    src = clean;
    name = "final-forge-rust-source";
    filter =
      path: type:
      let
        rel = lib.removePrefix (toString clean + "/") (toString path);
      in
      builtins.match "(installer|nix|flake\\.nix|flake\\.lock|README\\.md|CHANGELOG\\.md|changes\\.md|THIRD-PARTY-NOTICES\\.txt)(/.*)?" rel == null
      && (builtins.match "docs(/.*)?" rel == null || builtins.elem rel [ "docs" "docs/src" "docs/src/guides" "docs/src/guides/mcp.markdown" ]);
  };
  # The help is generated from the guides and CCL's reflection: it needs all of docs/.
  docsSrc = clean;

  profileEnv = lib.optionalAttrs (profile == "fast") {
    CARGO_PROFILE_RELEASE_LTO = "thin";
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
  };

  # No builder paths in the binaries, and no source folder to fall back to at run time (REL-13, as package-linux.sh).
  common = {
    inherit version src;
    doCheck = false;
    env = profileEnv // {
      CCL_SOURCE_DIR_OVERRIDE = "<not-bundled>";
      FINAL_FORGE_BUILD_ID = "nix";
    };
  };

  ide = rustPlatform.buildRustPackage (
    common
    // {
      pname = "final-forge-ide";
      cargoLock.lockFile = ../Cargo.lock;
      cargoBuildFlags = [
        "-p"
        "final-forge"
        "-p"
        "final-forge-tui"
        "--features"
        "final-forge/tui"
      ];
    }
  );

  # A component package that is its own workspace (own Cargo.lock), built as a library next to the IDE.
  data = rustPlatform.buildRustPackage (
    common
    // {
      pname = "ccl-data";
      # zstd-sys, the TLS crates and the SQLite engine are asked for the system libzstd, OpenSSL and SQLite (as on the Linux packages), found through pkg-config.
      nativeBuildInputs = [ pkg-config ];
      buildInputs = [
        zstd
        openssl
        sqlite
      ];
      cargoLock.lockFile = ../packages/data/Cargo.lock;
      cargoRoot = "packages/data";
      buildAndTestSubdir = "packages/data";
    }
  );

  # The design-time library of a package: the generated crate scripts/build-installer.ps1 (Write-DesignCrate) and
  # scripts/package-linux.sh write, with the package's own lock file.
  # `lock`: the package's own Cargo.lock, or the workspace's where that one is stale (the Charts lock lacks the `cc` that
  # ccl's build script needs; the package has no dependencies besides ccl, so the workspace lock covers it).
  designLib =
    pkg: lock:
    rustPlatform.buildRustPackage (
      common
      // {
        pname = "ccl-design-ccl-${pkg}";
        cargoLock.lockFile = lock;
        cargoRoot = "design-${pkg}";
        buildAndTestSubdir = "design-${pkg}";
        postPatch = ''
          mkdir -p design-${pkg}/src
          cp ${lock} design-${pkg}/Cargo.lock
          cat > design-${pkg}/Cargo.toml <<TOML
          [package]
          name = "ccl-design-ccl-${pkg}"
          version = "0.0.0"
          edition = "2024"
          publish = false

          [lib]
          crate-type = ["cdylib"]

          [dependencies]
          ccl = { path = "../crates/ccl", default-features = false }
          ccl-${pkg} = { path = "../packages/${pkg}" }

          [patch.crates-io]
          ccl = { path = "../crates/ccl" }

          [workspace]
          TOML
          printf '//! Made by nix/package.nix.\nccl::design_package!(ccl_${pkg}::register_classes);\n' > design-${pkg}/src/lib.rs
        '';
      }
    );

  # CCL's C ABI (libccl.so, libccl.a) and ccl-bindgen: for Nim, Zig, C and Go programs that load forms.
  capi = rustPlatform.buildRustPackage (
    common
    // {
      pname = "ccl-capi";
      cargoLock.lockFile = ../bindings/capi/Cargo.lock;
      cargoRoot = "bindings/capi";
      buildAndTestSubdir = "bindings/capi";
    }
  );

  # The offline help (docs/gen: the guides plus CCL's reflection).  Always the fast profile: it only runs once, here.
  help = rustPlatform.buildRustPackage (
    common
    // {
      pname = "final-forge-help";
      src = docsSrc;
      cargoLock.lockFile = ../docs/gen/Cargo.lock;
      cargoRoot = "docs/gen";
      buildAndTestSubdir = "docs/gen";
      env = common.env // {
        CARGO_PROFILE_RELEASE_LTO = "off";
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
      };
      postInstall = ''
        (cd docs/gen && "$out/bin/ccl-docs-gen" build)
        mkdir -p $out/html
        cp -r docs/out/html/. $out/html/
        rm -rf $out/bin
      '';
    }
  );

  designNet = designLib "net" ../packages/net/Cargo.lock;
  designCharts = designLib "charts" ../Cargo.lock;

  runtimeLibs = [
    gtk3
    glib
    cairo
    pango
    gdk-pixbuf
    atk
    harfbuzz
    fontconfig
    freetype
    libxkbcommon
    wayland
    libx11
    libxcursor
    libxi
    libxrandr
    libxcb
    libxext
    libxrender
    libxfixes
    libxinerama
    libglvnd
    vulkan-loader
  ];
in
stdenv.mkDerivation {
  pname = "final-forge";
  inherit version;
  dontUnpack = true;
  strictDeps = true;

  nativeBuildInputs = [
    makeWrapper
    wrapGAppsHook3
  ];
  # GTK is loaded with dlopen at run time, so nothing links it: buildInputs only feeds the hook's GIO, schema and
  # icon-theme paths.
  buildInputs = [
    gtk3
    glib
    gdk-pixbuf
    adwaita-icon-theme
    gsettings-desktop-schemas
    shared-mime-info
  ];
  dontWrapGApps = true;

  installPhase = ''
    runHook preInstall
    app=$out/lib/final-forge
    mkdir -p $out/bin $app $out/include/ccl $out/share/doc/final-forge $out/share/applications $out/share/mime/packages

    install -m755 ${ide}/bin/final-forge ${ide}/bin/final-forge-tui $out/bin/
    install -m755 ${capi}/bin/ccl-bindgen $out/bin/
    install -m644 ${data}/lib/libccl_data.so ${designNet}/lib/libccl_design_ccl_net.so ${designCharts}/lib/libccl_design_ccl_charts.so $app/
    install -m644 ${capi}/lib/libccl.so ${capi}/lib/libccl.a $out/lib/
    install -m644 ${src}/bindings/capi/include/*.h $out/include/ccl/

    # CCL's source: the sources every program the IDE builds depends on, and the samples (as package-linux.sh stages it).
    ccl=$app/ccl
    mkdir -p $ccl
    cp ${src}/Cargo.toml ${src}/Cargo.lock ${src}/LICENSE-MIT $ccl/
    cp ${../README.md} $ccl/README.md
    for d in crates/ccl crates/ccl-macros crates/tree-sitter-nim bindings packages samples; do
      [ -d ${src}/$d ] && mkdir -p $ccl/$d && cp -r ${src}/$d/. $ccl/$d/
    done
    chmod -R u+w $ccl
    sed -i -E 's|^(default-)?members = \[.*\]|\1members = ["crates/ccl", "crates/ccl-macros", "crates/tree-sitter-nim"]|' $ccl/Cargo.toml

    # Help, license, notices.
    cp -r ${help}/html $out/share/doc/final-forge/html
    cp ${../README.md} $out/share/doc/final-forge/README.md
    cp ${src}/LICENSE-MIT $out/share/doc/final-forge/
    cp ${../THIRD-PARTY-NOTICES.txt} $out/share/doc/final-forge/THIRD-PARTY-NOTICES.txt

    # Icons: the sizes the repository has, and the scalable one.
    assets=${src}/crates/final-forge/assets
    for s in 16 32 48 256; do
      install -Dm644 $assets/final-forge-$s.png $out/share/icons/hicolor/''${s}x''${s}/apps/final-forge.png
      install -Dm644 $assets/craw-$s.png $out/share/icons/hicolor/''${s}x''${s}/apps/final-forge-craw.png
    done
    install -Dm644 $assets/final-forge.svg $out/share/icons/hicolor/scalable/apps/final-forge.svg

    cat > $out/share/applications/final-forge.desktop <<DESKTOP
    [Desktop Entry]
    Type=Application
    Version=1.5
    Name=Final Forge
    GenericName=Rust IDE
    Comment=Lazarus/Delphi-style IDE for CCL applications
    Exec=$out/bin/final-forge %F
    TryExec=$out/bin/final-forge
    Icon=final-forge
    Terminal=false
    Categories=Development;IDE;
    Keywords=rust;ide;ccl;forms;designer;
    MimeType=application/x-final-forge-form;application/x-final-forge-craw-form;
    StartupWMClass=final-forge
    StartupNotify=true
    DESKTOP
    cat > $out/share/applications/final-forge-terminal.desktop <<DESKTOP
    [Desktop Entry]
    Type=Application
    Version=1.5
    Name=Final Forge (terminal)
    GenericName=Rust IDE
    Comment=Final Forge in the terminal
    Exec=$out/bin/final-forge-tui %F
    TryExec=$out/bin/final-forge-tui
    Icon=final-forge
    Terminal=true
    Categories=Development;IDE;ConsoleOnly;
    Keywords=rust;ide;ccl;terminal;tui;
    DESKTOP
    cat > $out/share/mime/packages/final-forge.xml <<MIME
    <?xml version="1.0" encoding="UTF-8"?>
    <mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
      <mime-type type="application/x-final-forge-form">
        <comment>Final Forge form</comment>
        <glob pattern="*.rfm"/>
        <icon name="final-forge"/>
      </mime-type>
      <mime-type type="application/x-final-forge-craw-form">
        <comment>Final Forge Craw form</comment>
        <glob pattern="*.crawform"/>
        <icon name="final-forge-craw"/>
      </mime-type>
    </mime-info>
    MIME
    runHook postInstall
  '';

  # GTK 3, the X11 and Wayland client libraries and GL/Vulkan are dlopen'ed by name: they must be on the library path.
  # The user's PATH comes first; git (and `extraPath`) is only a fallback; xdg-open, for the help in a browser, is the host's.
  preFixup = ''
    wrapProgram $out/bin/final-forge \
      "''${gappsWrapperArgs[@]}" \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs} \
      --suffix PATH : ${lib.makeBinPath ([ gitMinimal ] ++ extraPath)}
  '';

  passthru = {
    inherit
      ide
      data
      capi
      help
      src
      ;
    inherit designNet designCharts;
    inherit runtimeLibs;
  };

  meta = {
    description = "Delphi-style IDE with a form designer for CCL applications";
    license = lib.licenses.mit;
    mainProgram = "final-forge";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
  };
}
