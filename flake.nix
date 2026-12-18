{
  description = "Final Forge: a native IDE with a Delphi-style form designer, built on CCL";

  # nixos-unstable has rustc >= 1.98 (edition 2024), so no rust overlay is needed.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f system nixpkgs.legacyPackages.${system});
      build = pkgs: args: pkgs.callPackage ./nix/package.nix args;
    in
    {
      packages = forAll (
        _: pkgs:
        let
          ship = build pkgs { };
        in
        {
          default = ship;
          final-forge = ship;
          # Thin LTO, 16 codegen units: for iterating (`scripts/build-nix-package.sh --profile fast`).
          fast = build pkgs { profile = "fast"; };
          # The same with the user-facing toolchain on the END of the wrapper's PATH (a user's own tools still win).
          with-toolchain = build pkgs {
            extraPath = with pkgs; [
              cargo
              rustc
              rust-analyzer
              gdb
              sqlite
              xdg-utils
            ];
          };
          # The parts, for building or debugging one of them.
          ide = ship.ide;
          data = ship.data;
          capi = ship.capi;
          help = ship.help;
          design-net = ship.designNet;
          design-charts = ship.designCharts;
        }
      );

      apps = forAll (
        system: _: {
          default = {
            type = "app";
            program = "${self.packages.${system}.default}/bin/final-forge";
            meta.description = "Final Forge";
          };
          tui = {
            type = "app";
            program = "${self.packages.${system}.default}/bin/final-forge-tui";
            meta.description = "Final Forge in the terminal";
          };
        }
      );

      devShells = forAll (
        system: pkgs: {
          default = pkgs.mkShell {
            inputsFrom = [ ];
            packages =
              with pkgs;
              [
                rustc
                cargo
                clippy
                rustfmt
                rust-analyzer
                pkg-config
                cmake
                gcc
                python3
                git
              ]
              ++ self.packages.${system}.default.runtimeLibs;
            # GTK, X11, Wayland and GL are loaded with dlopen: the library path must name them.
            shellHook = ''
              export LD_LIBRARY_PATH=${pkgs.lib.makeLibraryPath self.packages.${system}.default.runtimeLibs}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
            '';
          };
        }
      );

      checks = forAll (
        system: pkgs:
        let
          # The built package starts, and carries what the IDE looks for beside its executable.
          smoke =
            pkg:
            pkgs.runCommand "final-forge-smoke"
              {
                nativeBuildInputs = [ pkg ];
              }
              ''
                export HOME=$TMPDIR
                final-forge --version
                final-forge-tui --version
                for f in lib/final-forge/ccl/Cargo.toml lib/final-forge/libccl_data.so \
                         lib/final-forge/libccl_design_ccl_net.so lib/final-forge/libccl_design_ccl_charts.so \
                         lib/libccl.so share/doc/final-forge/html/index.html share/applications/final-forge.desktop \
                         share/applications/final-forge-terminal.desktop share/doc/final-forge/LICENSE-MIT; do
                  test -e ${pkg}/$f || { echo "missing: $f"; exit 1; }
                done
                touch $out
              '';
        in
        {
          smoke = smoke self.packages.${system}.default;
          smoke-fast = smoke self.packages.${system}.fast;
        }
      );
    };
}
