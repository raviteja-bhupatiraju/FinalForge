#!/bin/bash
# Builds Final Forge's Windows release and its installer on a Linux server and brings the installer back.
#
#   scripts/build-windows-on-dn1.sh [HOST] [--check] [--no-help] [--keep-target] [--fresh]
#                                 [--fallback-gnu] [--chm-back] [--out DIR] [--setup]
#                                 [--no-craw] [--only-craw] [--remote-src P] [--fast] [--on-server]
#
#   HOST            the ssh host that builds (default: dn1).  Run this from WSL or any Linux/macOS shell
#                   in the repository; nothing here is specific to one machine.
#   --check         cargo check only (does the source compile for Windows?), no installer.
#   --no-help       reuse the server's last help build (docs/out) instead of generating it again.
#   --keep-target   keep the server's build folder between runs (the default; the flag says so out loud).
#   --fresh         delete the server's build folder first (a cold build).
#   --fallback-gnu  build with mingw-w64 (x86_64-pc-windows-gnu) instead of the MSVC ABI.
#   --chm-back      also bring FinalForge.chm back, next to the installer.
#   --out DIR       where the installer lands (default: dist/installer-dn1 in the repository).
#   --setup         install what the server needs (asks sudo for system packages) and exit.
#   --no-craw       leave the Craw tools (craw.exe: craw repl, craw lsp and craw dap are its modes) out of the installer.
#   --only-craw     build just the Craw tools on the server (nothing else, no installer) and exit.
#   --remote-src P  build the tree already at P on the server (a path relative to its home or absolute)
#                   instead of uploading this one: for trying the pipeline on a frozen snapshot.
#   --on-server     this script is running ON the build server: nothing is uploaded or fetched, the tree
#                   it sits in (or --remote-src P) is built in place, and the installer is left under
#                   <tree>/dist/installer-out[-fast].  Craw comes from $CRAW_SRC (default /mnt/c/Code/Craw;
#                   ~/code/Craw-winbuild is used as it is when that is missing or the same folder).
#   --fast          a FAST installer for test installs (see below).  Named FinalForge-Setup-<ver>-fast.exe.
#
# --fast: same files staged, same features, but built with [profile.release-fast] (opt-level 1, no LTO, 32
# codegen units, incremental, no symbols; panic = unwind as in release) into its OWN target folders
# (~/code/targets/winbuild-fast-x86_64-msvc, plus -data, -net and -capi), so the real release cache stays valid.
# The IDE, the data package, the Net design library, the C library, the Craw tools and the help are built at
# the same time (jobs split from free RAM and idle cores, as ~/rs-env.sh sizes them); the help is skipped
# when docs/ is unchanged since its last build; Inno compresses with lzma2/fast.  The fast IDE is larger and
# slower than the release one: for TESTING ONLY, never ship it.  Knobs (environment, fast only):
#   FAST_OPT=0|1|2|3 (opt-level), FAST_INCR=false (no incremental: smaller target, quicker cold build).
# The end of every run prints per-phase seconds, wall time, average cores busy, and the file sizes next
# to the last release build's, when there is one.  The Windows-side twin, scripts/build-installer.ps1,
# has no fast mode (it is only noted here).
#
# How it works: the source goes to HOST:~/code/RustStudio-winbuild (rsync, no build output, no dist,
# no installer/stage); there cargo-xwin cross-compiles for x86_64-pc-windows-msvc with clang-cl and
# lld-link against the Microsoft CRT and Windows SDK that `xwin` downloads once into ~/.cache/xwin
# (that download accepts Microsoft's license: https://go.microsoft.com/fwlink/?LinkId=2086102).
# The help is generated with docs/gen and chmcmd, CCL's source is staged as scripts/build-installer.ps1
# stages it (keep the two in step), and Inno Setup's ISCC.exe runs under Wine on installer/FinalForge.iss.
# Only the installer exe (and with --chm-back the CHM) comes back; sizes are printed before anything moves.
#
# What the server needs (--setup does all of it): clang, lld and llvm 19 or newer (apt), the rust target
# x86_64-pc-windows-msvc (rustup), cargo-xwin (cargo install), fp-utils for chmcmd (apt), wine with 32-bit
# support (apt, i386 multiarch) and Inno Setup 6 in a Wine prefix under ~/tools/wine-inno.

set -euo pipefail

HOST=dn1
CHECK=0 HELP=1 FRESH=0 GNU=0 CHM_BACK=0 SETUP=0 REMOTE_SRC=
CRAW=1 ONLY_CRAW=0 CRAW_SRC=${CRAW_SRC:-/mnt/c/Code/Craw}
FAST=0 ON_SERVER=0
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="$ROOT/dist/installer-dn1"
EXCLUDES="${RS_RSYNC_EXCLUDES:-$HOME/.config/final-forge-dev/rsync-excludes}"

while [ $# -gt 0 ]; do
  case "$1" in
    --check) CHECK=1 ;;
    --no-help) HELP=0 ;;
    --keep-target) FRESH=0 ;;
    --fresh) FRESH=1 ;;
    --fallback-gnu) GNU=1 ;;
    --chm-back) CHM_BACK=1 ;;
    --setup) SETUP=1 ;;
    --no-craw) CRAW=0 ;;
    --only-craw) ONLY_CRAW=1 ;;
    --fast) FAST=1 ;;
    --on-server) ON_SERVER=1 ;;
    --remote-src) shift; REMOTE_SRC=$1 ;;
    --out) shift; OUT=$(cd "$(dirname "$1")" 2>/dev/null && pwd)/$(basename "$1") ;;
    -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d'; exit 0 ;;
    -*) echo "unknown option $1 (see --help)" >&2; exit 2 ;;
    *) HOST=$1 ;;
  esac
  shift
done

SSH=(ssh -o BatchMode=yes -o LogLevel=ERROR -o ConnectTimeout=30)
INNO_VERSION=6.7.3
INNO_URL="https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe"
INNO_SHA256=9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732

# Runs the script on stdin on the server (or here, with --on-server).  $1: VAR=value assignments.
remote_bash() {
  if [ "$ON_SERVER" = 1 ]; then eval "env $1 bash -s"; else "${SSH[@]}" "$HOST" "$1 bash -s"; fi
}

# Excludes: the shared list when there is one, else sensible defaults.
RSYNC_EX=(--exclude target/ --exclude dist/ --exclude .venv/ --exclude node_modules/ --exclude zig-out/ --exclude .zig-cache/ --exclude nimcache/ --exclude /docs/out/ --exclude /.claude/ --exclude installer/stage/)
[ -f "$EXCLUDES" ] && RSYNC_EX=(--exclude-from="$EXCLUDES" --exclude installer/stage/)

if [ "$SETUP" = 1 ]; then
  echo "Setting up $HOST (system packages through sudo; everything else in your home folder)..."
  remote_bash "" <<'SETUPEOF'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive PATH=$HOME/.cargo/bin:$PATH
command -v apt-get >/dev/null || { echo "apt-get not found: install clang, lld, llvm, fp-utils and wine (with 32-bit support) with your package manager"; exit 1; }
sudo dpkg --add-architecture i386
sudo apt-get update -qq
sudo apt-get install -y clang lld llvm fp-utils wine wine64 wine32:i386 curl rsync
command -v rustup >/dev/null || { echo "rustup is missing: https://rustup.rs"; exit 1; }
rustup target add x86_64-pc-windows-msvc x86_64-pc-windows-gnu
command -v cargo-xwin >/dev/null || RUSTC_WRAPPER= cargo install cargo-xwin --locked
echo "Done. The Microsoft CRT and SDK are fetched by the first build."
SETUPEOF
  exit 0
fi

# Craw tools (release; the debug interpreter is slow): the IDE looks for them in <exe dir>\craw.  Uploaded
# here, built on the server (in the same run as the IDE; with --fast at the same time), in their own target
# dir, from a separate server copy; the stage step puts the four exes into stage/craw.
CRAW_DST_REL=code/Craw-winbuild
if [ "$CRAW" = 1 ] && [ "$CHECK" = 0 ] && [ "$ON_SERVER" = 1 ] && [ ! -d "$CRAW_SRC" ] && [ -d "$HOME/$CRAW_DST_REL" ]; then
  CRAW_SRC=$HOME/$CRAW_DST_REL      # on the server: use the copy already there
fi
if [ "$CRAW" = 1 ] && [ "$CHECK" = 0 ] && [ ! -d "$CRAW_SRC" ]; then
  echo "warning: Craw source not found at $CRAW_SRC: the installer will have no Craw tools (set CRAW_SRC or use --no-craw)" >&2
  CRAW=0
fi
if [ "$CRAW" = 1 ] && [ "$CHECK" = 0 ]; then
  CRAW_EX=(--exclude target/ --exclude .git/ --exclude node_modules/ --exclude dist/ --exclude tutorial-project/ --exclude paper/ --exclude '*.pdf' --exclude '*.vsix')
  if [ "$ON_SERVER" = 1 ]; then
    mkdir -p "$HOME/code"
    if [ "$(cd "$CRAW_SRC" && pwd -P)" != "$(mkdir -p "$HOME/$CRAW_DST_REL" && cd "$HOME/$CRAW_DST_REL" && pwd -P)" ]; then
      echo "== Craw tools: copy $CRAW_SRC"
      rsync -a --delete "${CRAW_EX[@]}" "$CRAW_SRC/" "$HOME/$CRAW_DST_REL/"
    fi
  else
    echo "== Craw tools: upload $CRAW_SRC"
    "${SSH[@]}" "$HOST" 'mkdir -p ~/code'
    rsync -a --delete "${CRAW_EX[@]}" -e "ssh -o BatchMode=yes -o LogLevel=ERROR" "$CRAW_SRC/" "$HOST:$CRAW_DST_REL/"
  fi
fi
[ "$ONLY_CRAW" = 1 ] && [ "$CRAW" = 0 ] && { echo "--only-craw needs the Craw source and no --check" >&2; exit 2; }

if [ -z "$REMOTE_SRC" ] && [ "$ON_SERVER" = 0 ]; then
echo "== What goes up (dry run)"
SIZE=$(rsync -rn --stats "${RSYNC_EX[@]}" -e "ssh -o BatchMode=yes -o LogLevel=ERROR" "$ROOT/" "$HOST:code/RustStudio-winbuild/" | awk '/Number of regular files transferred/ {f=$NF} /Total transferred file size/ {b=$5} END {print f " files, " b " bytes"}')
echo "   $SIZE"
"${SSH[@]}" "$HOST" 'mkdir -p ~/code'
rsync -a --delete "${RSYNC_EX[@]}" --exclude 'installer/stage/' -e "ssh -o BatchMode=yes -o LogLevel=ERROR" "$ROOT/" "$HOST:code/RustStudio-winbuild/"
fi
# On the server with no --remote-src: build the tree this script sits in.
[ "$ON_SERVER" = 1 ] && [ -z "$REMOTE_SRC" ] && REMOTE_SRC=$ROOT

VERSION=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$ROOT/crates/final-forge/Cargo.toml" | head -1)
# REL-12: what was built (shown by About and --version): the commit (plus -dirty) and the UTC date.  The server's copy has no
# .git, so the id is made here and handed over.
if [ -z "${FINAL_FORGE_BUILD_ID:-}" ]; then
  FINAL_FORGE_BUILD_ID=unknown
  if git -C "$ROOT" rev-parse --short=12 HEAD >/dev/null 2>&1; then
    FINAL_FORGE_BUILD_ID="$(git -C "$ROOT" rev-parse --short=12 HEAD)$([ -n "$(git -C "$ROOT" status --porcelain 2>/dev/null)" ] && echo -dirty)-$(date -u +%Y%m%d)"
  fi
fi
echo "== Building Final Forge $VERSION for Windows on $HOST (check=$CHECK help=$HELP gnu=$GNU fresh=$FRESH fast=$FAST)"

REMOTE_LOG=$(mktemp)
trap 'rm -f "$REMOTE_LOG"' EXIT
remote_bash "RS_TARGET_DIR='${RS_TARGET_DIR:-}' REMOTE_SRC='$REMOTE_SRC' CRAW=$CRAW ONLY_CRAW=$ONLY_CRAW CHECK=$CHECK HELP=$HELP FRESH=$FRESH GNU=$GNU FAST=$FAST FAST_OPT='${FAST_OPT:-1}' FAST_INCR='${FAST_INCR:-true}' FINAL_FORGE_BUILD_ID='$FINAL_FORGE_BUILD_ID' SIGN_CMD='${SIGN_CMD:-}' VERSION=$VERSION INNO_VERSION=$INNO_VERSION INNO_URL='$INNO_URL' INNO_SHA256=$INNO_SHA256" <<'REMOTE' | tee "$REMOTE_LOG"
set -euo pipefail
export PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH
# The server's shared environment (compile cache, job count) when it has one.
[ -f ~/rs-env.sh ] && source ~/rs-env.sh
LLVM_BIN=$(ls -d /usr/lib/llvm-*/bin 2>/dev/null | sort -V | tail -1 || true)
[ -n "$LLVM_BIN" ] && export PATH=$LLVM_BIN:$PATH
export XWIN_ACCEPT_LICENSE=1 XWIN_CACHE_DIR=$HOME/.cache/xwin
SRC=$HOME/code/RustStudio-winbuild
if [ -n "$REMOTE_SRC" ]; then case "$REMOTE_SRC" in /*) SRC=$REMOTE_SRC ;; *) SRC=$HOME/$REMOTE_SRC ;; esac; fi
cd "$SRC"
TARGET=x86_64-pc-windows-msvc
[ "$GNU" = 1 ] && TARGET=x86_64-pc-windows-gnu
ARCH_ABI=${TARGET%%-*}-${TARGET##*-}
export FINAL_FORGE_BUILD_ID
# REL-13: no builder's folders in the binaries, and no source folder to fall back on at run time.
REMAP="--remap-path-prefix=$SRC=. --remap-path-prefix=$HOME/.cargo=~/.cargo"
export CCL_SOURCE_DIR_OVERRIDE='<not-bundled>'
# REL-04 / D6: the Visual C++ runtime is linked in (not for lane_capi: its static library is linked into user programs with /MD).
CRT_STATIC=
T0=$(date +%s)
LOGDIR=$(mktemp -d); : > "$LOGDIR/phases"
# Seconds a phase took, remembered for the summary.
timed() { local n=$1 s rc=0; shift; s=$(date +%s); "$@" || rc=$?; echo "$n $(( $(date +%s) - s ))" >> "$LOGDIR/phases"; return $rc; }

# Target folders and profile.  Release: one shared target folder, the IDE's.  Fast: its own folders, one per
# parallel cargo (cargo locks a target folder for a whole build), the release cache untouched.
if [ "$FAST" = 1 ]; then
  BASE_T=${RS_TARGET_DIR:-$HOME/code/targets/winbuild-fast-$ARCH_ABI}
  T_IDE=$BASE_T T_DATA=$BASE_T-data T_NET=$BASE_T-net T_CHARTS=$BASE_T-charts T_CAPI=$BASE_T-capi
  PFLAG=(--profile release-fast) PDIR=release-fast SUFFIX=-fast
  export CARGO_PROFILE_RELEASE_FAST_OPT_LEVEL=$FAST_OPT CARGO_PROFILE_RELEASE_FAST_INCREMENTAL=$FAST_INCR
  OUTNAME=installer-out-fast COMPRESSION=lzma2/fast
else
  BASE_T=${RS_TARGET_DIR:-$HOME/code/targets/winbuild-$ARCH_ABI}
  T_IDE=$BASE_T T_DATA=$BASE_T T_NET=$BASE_T T_CHARTS=$BASE_T T_CAPI=$BASE_T
  PFLAG=(--release) PDIR=release SUFFIX=
  OUTNAME=installer-out COMPRESSION=lzma2/ultra
fi
CRAW_T=$HOME/code/targets/craw-$ARCH_ABI     # Craw is built exactly as for a release in both modes (same cache)
if [ "$FRESH" = 1 ]; then rm -rf "$T_IDE" "$T_DATA" "$T_NET" "$T_CHARTS" "$T_CAPI"; fi
need() { command -v "$1" >/dev/null || { echo "missing on the server: $1 ($2). Run: scripts/build-windows-on-dn1.sh <host> --setup" >&2; exit 1; }; }
need cargo "rustup, https://rustup.rs"
rustup target list --installed | grep -qx "$TARGET" || { echo "rust target $TARGET missing: rustup target add $TARGET (or --setup)" >&2; exit 1; }

if [ "$GNU" = 1 ]; then
  need x86_64-w64-mingw32-gcc "apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64"
  export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++ AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
  # No extra DLLs next to the exe: link libgcc, libstdc++ and winpthreads statically.
  export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static -C link-arg=-static-libgcc -C link-arg=-static-libstdc++"
  BUILD=(cargo build)
  RUSTCB=(cargo rustc)
  CHECKC=(cargo check)
else
  need clang-cl "apt install clang lld llvm (or --setup)"
  need cargo-xwin "cargo install cargo-xwin --locked (or --setup)"
  BUILD=(cargo xwin build)
  CRT_STATIC="-C target-feature=+crt-static"
  RUSTCB=(cargo xwin rustc)
  CHECKC=(cargo xwin check)
  # llvm-rc looks for the icon named in crates/final-forge/assets/final-forge.rc next to the preprocessed .rc in OUT_DIR:
  # the INCLUDE path (also llvm-rc's) points it at crates/final-forge/.
  export INCLUDE="$SRC/ide${INCLUDE:+:$INCLUDE}"
fi

# ---- the build lanes: each is a function, run one after the other (release) or all at once (--fast) ----
lane_craw() {
  local CT=$TARGET try ok=0 CR
  export CARGO_TARGET_DIR=$CRAW_T
  cd "$HOME/code/Craw-winbuild"
  echo "-- Craw: release $CT (retries on a rustc SIGSEGV, see Craw's README)"
  for try in 1 2 3; do
    if env -u CL -u INCLUDE RUSTFLAGS="${RUSTFLAGS:-} $CRT_STATIC" "${BUILD[@]}" --release --target "$CT" --bin craw >craw-build.log 2>&1; then ok=1; break; fi
    if grep -q 'SIGSEGV' craw-build.log; then echo "   rustc crashed (SIGSEGV), attempt $try of 3"; else break; fi
  done
  tail -n 5 craw-build.log
  [ "$ok" = 1 ] || { echo "Craw build failed" >&2; return 1; }
  CR=$CRAW_T/$CT/release
  for f in craw; do [ -f "$CR/$f.exe" ] || { echo "missing $f.exe" >&2; return 1; }; done
}
lane_ide() {
  export CARGO_TARGET_DIR=$T_IDE
  echo "-- the IDE (${PFLAG[*]}, $TARGET)"
  RUSTFLAGS="${RUSTFLAGS:-} $REMAP $CRT_STATIC" "${BUILD[@]}" "${PFLAG[@]}" --locked --target "$TARGET" -p final-forge -p final-forge-tui --features final-forge/tui
}
lane_data() {
  export CARGO_TARGET_DIR=$T_DATA
  echo "-- the data package (ccl_data.dll)"
  RUSTFLAGS="${RUSTFLAGS:-} $REMAP $CRT_STATIC" "${BUILD[@]}" "${PFLAG[@]}" --locked --target "$TARGET" --manifest-path packages/data/Cargo.toml --target-dir "$T_DATA"
}
# The Net package ships its design-time library prebuilt (ccl_design_ccl_net.dll, beside final-forge.exe), so
# the IDE does not build it with cargo on first start: the same small crate the IDE would write for it.
lane_net() {
  export CARGO_TARGET_DIR=$T_NET
  echo "-- the Net package's design-time library (ccl_design_ccl_net.dll)"
  local ROOT=$SRC NETD=$T_NET/design/ccl-net
  mkdir -p "$NETD/src"
  cat > "$NETD/Cargo.toml" <<TOML
[package]
name = "ccl-design-ccl-net"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
ccl = { path = "$ROOT/crates/ccl", default-features = false }
ccl-net = { path = "$ROOT/packages/net" }

[patch.crates-io]
ccl = { path = "$ROOT/crates/ccl" }

[workspace]
TOML
  if [ "$FAST" = 1 ]; then cat >> "$NETD/Cargo.toml" <<TOML

[profile.release-fast]
inherits = "release"
opt-level = 1
lto = false
codegen-units = 32
incremental = true
debug = 0
strip = true
TOML
  fi
  printf '//! Made by scripts/build-windows-on-dn1.sh.\nccl::design_package!(ccl_net::register_classes);\n' > "$NETD/src/lib.rs"
  # (no lock file for the generated crate: resolved fresh)
  RUSTFLAGS="${RUSTFLAGS:-} $REMAP $CRT_STATIC" "${BUILD[@]}" "${PFLAG[@]}" --target "$TARGET" --manifest-path "$NETD/Cargo.toml" --target-dir "$T_NET"
}
# The Charts package ships its design-time library prebuilt (ccl_design_ccl_charts.dll, beside final-forge.exe), so
# the IDE does not build it with cargo on first start: the same small crate the IDE would write for it.
lane_charts() {
  export CARGO_TARGET_DIR=$T_CHARTS
  echo "-- the Charts package's design-time library (ccl_design_ccl_charts.dll)"
  local ROOT=$SRC CHARTSD=$T_CHARTS/design/ccl-charts
  mkdir -p "$CHARTSD/src"
  cat > "$CHARTSD/Cargo.toml" <<TOML
[package]
name = "ccl-design-ccl-charts"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
ccl = { path = "$ROOT/crates/ccl", default-features = false }
ccl-charts = { path = "$ROOT/packages/charts" }

[patch.crates-io]
ccl = { path = "$ROOT/crates/ccl" }

[workspace]
TOML
  if [ "$FAST" = 1 ]; then cat >> "$CHARTSD/Cargo.toml" <<TOML

[profile.release-fast]
inherits = "release"
opt-level = 1
lto = false
codegen-units = 32
incremental = true
debug = 0
strip = true
TOML
  fi
  printf '//! Made by scripts/build-windows-on-dn1.sh.\nccl::design_package!(ccl_charts::register_classes);\n' > "$CHARTSD/src/lib.rs"
  RUSTFLAGS="${RUSTFLAGS:-} $REMAP $CRT_STATIC" "${BUILD[@]}" "${PFLAG[@]}" --target "$TARGET" --manifest-path "$CHARTSD/Cargo.toml" --target-dir "$T_CHARTS"
}
# The CCL C library: bindings/capi is its own workspace.  It is the Craw `ui` library's DLL
# (<exe dir>\craw\ccl.dll, only staged when the Craw tools are in the installer) and the PREBUILT CCL RUNTIME
# of Nim, Zig and Go projects (<exe dir>\ccl-runtime\windows-x86_64, see stage): the same crate the IDE builds for a
# project without component packages (crates/forge-kit/src/lang/capi.rs, capi_cache.rs), so the first such project need not compile
# CCL.  The system libraries the static library needs (what the IDE records in lib\native-libs.txt) come from a
# second `cargo rustc ... -- --print native-static-libs` (the library only, CCL itself stays built).
lane_capi() {
  export CARGO_TARGET_DIR=$T_CAPI
  echo "-- the CCL C library (ccl.dll, ccl.lib, ccl-bindgen) for the prebuilt CCL runtime and Craw programs"
  # The same RUSTFLAGS for both runs below (or CCL is compiled twice); the dynamic CRT stays (see CRT_STATIC).
  export RUSTFLAGS="${RUSTFLAGS:-} $REMAP"
  "${BUILD[@]}" "${PFLAG[@]}" --locked --target "$TARGET" --manifest-path bindings/capi/Cargo.toml --target-dir "$T_CAPI" || return 1
  local rel=$T_CAPI/$TARGET/$PDIR log=$LOGDIR/capi-native.log
  rm -f "$rel/native-libs.txt"
  if "${RUSTCB[@]}" "${PFLAG[@]}" --locked --target "$TARGET" --manifest-path bindings/capi/Cargo.toml --target-dir "$T_CAPI" --lib -- --print native-static-libs > "$log" 2>&1; then
    sed -n 's/.*native-static-libs: *//p' "$log" | tail -1 > "$rel/native-libs.txt"
  fi
  [ -s "$rel/native-libs.txt" ] || { echo "warning: no native-static-libs for the prebuilt CCL runtime (see $log): the installer gets none" >&2; rm -f "$rel/native-libs.txt"; }
  return 0
}
# The help, regenerated only when docs/ changed (--fast) or when asked (always, unless --no-help).
help_hash() { ( find docs \( -path docs/out -o -name target \) -prune -o -type f -print0 | sort -z | xargs -0 sha1sum; sha1sum README.md ) | sha1sum | cut -d' ' -f1; }
lane_help() {
  local h
  if [ "$FAST" = 1 ] && [ "$HELP" = 1 ] && [ -f docs/out/FinalForge.chm ] && [ "$(cat docs/out/.help-hash 2>/dev/null)" = "$(help_hash)" ]; then
    echo "-- the help: docs unchanged since its last build, reused"; return 0
  fi
  if [ "$HELP" = 1 ] || [ ! -f docs/out/FinalForge.chm ]; then
    need chmcmd "apt install fp-utils (or --setup)"
    echo "-- the help"
    h=$(help_hash)
    cargo run --quiet --manifest-path docs/gen/Cargo.toml -- build || return 1
    echo "$h" > docs/out/.help-hash
  else
    echo "-- the help: --no-help, reused"
  fi
}

# Jobs for the parallel lanes: the whole budget is what is free in RAM (1.5 GB a job, down to a 10% floor,
# as ~/rs-env.sh counts) and the cores; the IDE, the long pole, gets half, the data package a third.
budget() {
  local total avail m c
  total=$(awk '/MemTotal/ {print $2}' /proc/meminfo); avail=$(awk '/MemAvailable/ {print $2}' /proc/meminfo)
  m=$(( (avail - total / 10) / (1536 * 1024) )); c=$(nproc)
  [ "$m" -gt "$c" ] && m=$c
  [ "$m" -lt 8 ] && m=8
  echo "$m"
}

# run NAME FUNC [JOBS]: fast runs it in the background (output to a log), release runs it now.
PIDS=()
run() {
  local n=$1 f=$2 j=${3:-}
  if [ "$FAST" = 1 ]; then
    ( [ -n "$j" ] && export CARGO_BUILD_JOBS=$j; timed "$n" "$f" ) > "$LOGDIR/$n.log" 2>&1 &
    PIDS+=("$!:$n")
    # cargo-xwin (re)makes ~/.cache/xwin/clang-cl at its start: two starting together trip over each other.
    sleep 4
  else
    # In a subshell: a lane that changes directory (Craw's) must not move the next one.
    ( timed "$n" "$f" )
  fi
}
wait_all() {
  local e p n bad=0
  for e in "${PIDS[@]:-}"; do
    [ -n "$e" ] || continue
    p=${e%%:*}; n=${e#*:}
    if wait "$p"; then echo "-- [$n] ok:"; tail -n 3 "$LOGDIR/$n.log" | sed 's/^/     /'
    else echo "-- [$n] FAILED:"; tail -n 60 "$LOGDIR/$n.log" | sed 's/^/     /'; bad=1; fi
  done
  PIDS=()
  [ "$bad" = 0 ] || { echo "a lane failed; logs are in $LOGDIR" >&2; exit 1; }
}

if [ "$ONLY_CRAW" = 1 ]; then
  timed craw lane_craw
  echo "-- Craw built"; ls -l "$CRAW_T/$TARGET/release/"*.exe
  exit 0
fi

if [ "$CHECK" = 1 ]; then
  echo "-- cargo check for $TARGET"
  "${CHECKC[@]}" --target "$TARGET" -p final-forge --lib --tests
  echo "check passed"
  exit 0
fi

B=$(budget)
j() { local v=$(( B * $1 / $2 )); [ "$v" -lt 3 ] && v=3; echo "$v"; }
if [ "$FAST" = 1 ]; then echo "-- fast build: parallel lanes, job budget $B (ide $(j 1 2), data $(j 1 3), others $(j 1 6))"; fi

# Release: Craw first, then the IDE, as before.  Fast: everything at once.
[ "$CRAW" = 1 ] && run craw lane_craw "$(j 1 6)"
run ide lane_ide "$(j 1 2)"
run data lane_data "$(j 1 3)"
run net lane_net "$(j 1 6)"
run charts lane_charts "$(j 1 6)"
run capi lane_capi "$(j 1 6)"
run help lane_help "$(j 1 6)"
wait_all

REL_IDE=$T_IDE/$TARGET/$PDIR REL_DATA=$T_DATA/$TARGET/$PDIR REL_NET=$T_NET/$TARGET/$PDIR REL_CHARTS=$T_CHARTS/$TARGET/$PDIR REL_CAPI=$T_CAPI/$TARGET/$PDIR
EXE=$REL_IDE/final-forge.exe; TUI=$REL_IDE/final-forge-tui.exe; DLL=$REL_DATA/ccl_data.dll; NETDLL=$REL_NET/ccl_design_ccl_net.dll; CHARTSDLL=$REL_CHARTS/ccl_design_ccl_charts.dll
NEED=("$EXE" "$TUI" "$DLL" "$NETDLL" "$CHARTSDLL" "$REL_CAPI/ccl.dll")
for f in "${NEED[@]}"; do
  [ -f "$f" ] || { echo "build output missing: $f" >&2; exit 1; }
done
# REL-04: no shipped binary may import the Visual C++ runtime (the imports are read with llvm-readobj).
if [ "$GNU" = 0 ]; then
  if command -v llvm-readobj >/dev/null; then
    for f in "$EXE" "$DLL" "$NETDLL" "$CHARTSDLL"; do
      if llvm-readobj --coff-imports "$f" | grep -qi 'vcruntime140\|msvcp140'; then
        echo "$f imports the Visual C++ runtime: it must be linked statically (-C target-feature=+crt-static)" >&2; exit 1
      fi
    done
  else
    echo "warning: llvm-readobj not found: not checking the binaries for VCRUNTIME140 imports" >&2
  fi
fi
HELP_HTML=docs/out/html; HELP_CHM=docs/out/FinalForge.chm
[ -d "$HELP_HTML" ] || echo "warning: no HTML help"
[ -f "$HELP_CHM" ] || echo "warning: no FinalForge.chm"

stage() {
echo "-- the stage (mirrors scripts/build-installer.ps1)"
STAGE=$SRC/installer/stage
# REL-01 / REL-02: the license texts and the third-party notices go into every build.
for f in LICENSE-MIT THIRD-PARTY-NOTICES.txt; do
  [ -f "$f" ] || { echo "$f is missing from the repository root (THIRD-PARTY-NOTICES.txt: run scripts/third-party-notices.sh)" >&2; exit 1; }
done
# REL-07: the prebuilt runtime's recipe is the one the IDE expects (capi_cache.rs), not a copy of its number.
RECIPE=$(sed -n 's/^pub const RECIPE: &str = "\([0-9]*\)";/\1/p' crates/forge-kit/src/lang/capi_cache.rs | head -1)
[ -n "$RECIPE" ] || { echo "could not read RECIPE from crates/forge-kit/src/lang/capi_cache.rs" >&2; exit 1; }
rm -rf "$STAGE"; mkdir -p "$STAGE/ccl"
cp "$EXE" "$TUI" "$DLL" "$NETDLL" "$CHARTSDLL" README.md LICENSE-MIT THIRD-PARTY-NOTICES.txt "$STAGE/"
[ -d "$HELP_HTML" ] && cp -r "$HELP_HTML" "$STAGE/help"
[ -f "$HELP_CHM" ] && cp "$HELP_CHM" "$STAGE/"
if [ "$CRAW" = 1 ]; then
  CR=$CRAW_T/$TARGET/release
  mkdir -p "$STAGE/craw"
  for f in craw; do cp "$CR/$f.exe" "$STAGE/craw/"; done
  # The `ui` library for Craw programs: the CCL DLL and ui.craw (the tools also carry a copy of it) beside the tools.
  cp "$REL_CAPI/ccl.dll" "$STAGE/craw/"
  [ -f "$HOME/code/Craw-winbuild/lib/ui.craw" ] && cp "$HOME/code/Craw-winbuild/lib/ui.craw" "$STAGE/craw/"
fi
# The prebuilt CCL runtime (crates/forge-kit/src/lang/capi_cache.rs `Prebuilt`): the IDE copies it into the user's cache for a
# project without component packages, so no project compiles CCL first.  Complete or absent (it then builds as before).
if [ -f "$REL_CAPI/ccl.lib" ] && [ -f "$REL_CAPI/ccl.dll.lib" ] && [ -f "$REL_CAPI/ccl-bindgen.exe" ] && [ -s "$REL_CAPI/native-libs.txt" ]; then
  RT=$STAGE/ccl-runtime/windows-${TARGET%%-*}
  mkdir -p "$RT/lib/dll" "$RT/bin"
  cp "$REL_CAPI/ccl.lib" "$REL_CAPI/native-libs.txt" "$RT/lib/"
  cp "$REL_CAPI/ccl.dll" "$RT/lib/dll/"
  cp "$REL_CAPI/ccl.dll.lib" "$RT/lib/dll/"
  cp "$REL_CAPI/ccl-bindgen.exe" "$RT/bin/"
  # `recipe` is capi_cache::RECIPE; `id` tells one build of the runtime from another (a user's copy is refreshed when it changes).
  printf 'target=windows-%s\npackages=\nid=%s\nrecipe=%s\n' "${TARGET%%-*}" "$(cat "$RT/lib/ccl.lib" "$RT/lib/dll/ccl.dll" "$RT/bin/ccl-bindgen.exe" | sha256sum | cut -c1-16)" "$RECIPE" > "$RT/prebuilt.stamp"
  echo "   prebuilt CCL runtime: $(du -sm "$RT" | cut -f1) MB"
else
  echo "warning: no prebuilt CCL runtime in the stage (ccl.lib, ccl-bindgen.exe or native-libs.txt missing)" >&2
fi
cp Cargo.toml README.md LICENSE-MIT "$STAGE/ccl/"
# REL-22: the workspace lock file pins what a new project resolves; cargo drops the entries the three members do not need.
cp Cargo.lock "$STAGE/ccl/"
# The root manifest is a workspace (`.` and `ide`); the bundle has no IDE source, so its workspace is CCL alone.
python3 - "$STAGE/ccl/Cargo.toml" <<'PY'
import re, sys
p = sys.argv[1]
t = open(p, newline="").read()
t = re.sub(r'(?ms)^(default-)?members = \[.*?\]', r'\1members = ["crates/ccl", "crates/ccl-macros", "crates/tree-sitter-nim"]', t)
open(p, "w", newline="").write(t)
PY
for d in crates/ccl crates/ccl-macros crates/tree-sitter-nim bindings packages samples; do
  [ -d "$d" ] || continue
  mkdir -p "$STAGE/ccl/$d"
  rsync -a --exclude target --exclude node_modules --exclude .git --exclude .forge --exclude zig-out --exclude .zig-cache --exclude nimcache --exclude __pycache__ \
        --exclude '*.pdb' --exclude '*.exe' --exclude '*.obj' "$d/" "$STAGE/ccl/$d/"
done
(cd "$STAGE/ccl" && cargo metadata --offline --format-version 1 --manifest-path Cargo.toml >/dev/null 2>&1) || echo "note: could not trim the bundle's Cargo.lock offline; the full workspace lock is shipped" >&2
# REL-12: what was built (beside the exe): the build id, the compiler and the SHA-256 of each binary.
{
  echo "Final Forge $VERSION"
  echo "build id: $FINAL_FORGE_BUILD_ID"
  echo "rustc: $(rustc -V)"
  echo "target: $TARGET"
  echo
  (cd "$STAGE" && find . -maxdepth 2 \( -name '*.exe' -o -name '*.dll' \) -not -path './ccl/*' -print0 | sort -z | xargs -0 sha256sum)
} > "$STAGE/BUILD-INFO.txt"
# REL-19: signing is off unless SIGN_CMD is set: a command with {file} for the file, for example
#   SIGN_CMD='osslsigncode sign -certs c.pem -key k.pem -h sha256 -t http://timestamp.digicert.com -in {file} -out {file}.signed && mv {file}.signed {file}'
# (the certificate and its password come from the environment, never from the repository).
sign() {
  [ -n "$SIGN_CMD" ] || return 0
  local f cmd
  for f in "$@"; do
    cmd=${SIGN_CMD//\{file\}/$f}
    bash -c "$cmd" || { echo "signing failed for $f" >&2; exit 1; }
  done
}
SIGN_CMD=${SIGN_CMD:-}
while IFS= read -r -d '' f; do sign "$f"; done < <(find "$STAGE" -type f \( -name '*.exe' -o -name '*.dll' \) -not -path "$STAGE/ccl/*" -print0)
echo "   staged $(du -sm "$STAGE" | cut -f1) MB"
}
timed stage stage

iscc() {
echo "-- Inno Setup under Wine ($COMPRESSION)"
need wine "apt install wine wine32:i386 (or --setup)"
export WINEPREFIX=$HOME/tools/wine-inno/prefix WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
ISCC="$WINEPREFIX/drive_c/InnoSetup6/ISCC.exe"
# Wine wants a display for its first start and for Inno's installer: a private virtual one.
XPID=
if [ -z "${DISPLAY:-}" ] || ! xdpyinfo >/dev/null 2>&1; then
  if command -v Xvfb >/dev/null; then
    D=$((100 + $$ % 100)); Xvfb ":$D" -screen 0 640x480x24 >/dev/null 2>&1 & XPID=$!; export DISPLAY=":$D"; sleep 1
  elif command -v Xvnc >/dev/null; then
    D=$((100 + $$ % 100)); Xvnc ":$D" -SecurityTypes None -localhost >/dev/null 2>&1 & XPID=$!; export DISPLAY=":$D"; sleep 1
  fi
fi
trap '[ -n "$XPID" ] && kill "$XPID" 2>/dev/null || true' EXIT
if [ ! -f "$ISCC" ]; then
  echo "   installing Inno Setup $INNO_VERSION into the Wine prefix (once)"
  mkdir -p "$HOME/tools/wine-inno/dl"
  curl -fsSL -o "$HOME/tools/wine-inno/dl/innosetup.exe" "$INNO_URL"
  echo "$INNO_SHA256  $HOME/tools/wine-inno/dl/innosetup.exe" | sha256sum -c - || { echo "Inno Setup download does not match its pinned checksum" >&2; exit 1; }
  wine "$HOME/tools/wine-inno/dl/innosetup.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- '/DIR=C:\InnoSetup6' >/dev/null 2>&1
fi
[ -f "$ISCC" ] || { echo "ISCC.exe did not install under Wine" >&2; exit 1; }
OUTDIR=$SRC/dist/$OUTNAME; rm -rf "$OUTDIR"; mkdir -p "$OUTDIR"
( cd "$SRC/installer" && wine "$ISCC" "/DAppVersion=$VERSION" "/DCompressionLevel=$COMPRESSION" ${SUFFIX:+"/DFileSuffix=$SUFFIX"} "/O$(winepath -w "$OUTDIR")" FinalForge.iss )
# REL-19: the setup program (Inno under Wine cannot sign the uninstaller: only the setup is signed here), and SHA256SUMS beside it.
for f in "$OUTDIR"/FinalForge-Setup-*.exe; do sign "$f"; done
( cd "$OUTDIR" && sha256sum FinalForge-Setup-*.exe > SHA256SUMS )
[ -n "$SIGN_CMD" ] || echo "NOT SIGNED: SmartScreen will warn (set SIGN_CMD, see stage())"
ls -l "$OUTDIR"
}
timed installer iscc

# ---- the summary: phases, wall time, average cores busy, sizes next to the last release build's ----
WALL=$(( $(date +%s) - T0 ))
echo "== Timings (seconds; lanes of a --fast run overlap)"
awk '{printf "   %-10s %5d\n", $1, $2}' "$LOGDIR/phases"
# bash's `times`: second line is the children's user and system CPU (every cargo, rustc, cc1plus, wine waited for).
times > "$LOGDIR/times"      # (not in a $(...): a subshell has no children yet)
CPU=$(sed -n 2p "$LOGDIR/times" | awk '{for (i = 1; i <= 2; i++) { split($i, a, /[ms]/); s += a[1] * 60 + a[2] } printf "%d", s}')
echo "   wall       $WALL s, CPU $CPU s, about $(awk -v c="$CPU" -v w="$WALL" 'BEGIN {printf "%.1f", c / (w > 0 ? w : 1)}') cores busy on average"
sz() { [ -f "$1" ] && stat -c %s "$1" | awk '{printf "%.1f MB", $1 / 1048576}' || echo "-"; }
REF=$HOME/code/targets/winbuild-$ARCH_ABI/$TARGET/release
echo "== Sizes${SUFFIX:+ (this fast build vs the last release build in $REF)}"
printf '   %-22s %12s %12s\n' file this release
printf '   %-22s %12s %12s\n' final-forge.exe "$(sz "$EXE")" "$(sz "$REF/final-forge.exe")"
printf '   %-22s %12s %12s\n' ccl_data.dll "$(sz "$DLL")" "$(sz "$REF/ccl_data.dll")"
printf '   %-22s %12s %12s\n' ccl_design_ccl_net.dll "$(sz "$NETDLL")" "$(sz "$REF/ccl_design_ccl_net.dll")"
printf '   %-22s %12s %12s\n' ccl_design_ccl_charts.dll "$(sz "$CHARTSDLL")" "$(sz "$REF/ccl_design_ccl_charts.dll")"
INST=$(ls "$OUTDIR"/FinalForge-Setup-*.exe | head -1)
OLD=$(ls "$HOME/code/RustStudio-winbuild/dist/installer-out"/FinalForge-Setup-*.exe 2>/dev/null | grep -v -- '-fast' | head -1 || true)
printf '   %-22s %12s %12s\n' installer "$(sz "$INST")" "$([ -n "$OLD" ] && sz "$OLD" || echo -)"
echo "-- done in $WALL s: $INST"
echo "OUTPUT_DIR=$OUTDIR"
REMOTE

OUTDIR_REMOTE=$(sed -n 's/^OUTPUT_DIR=//p' "$REMOTE_LOG" | tail -1)
[ -n "$OUTDIR_REMOTE" ] || exit 0       # --check, --only-craw
if [ "$ON_SERVER" = 1 ]; then
  echo "Installer: $(ls "$OUTDIR_REMOTE"/*.exe)"
  exit 0
fi
echo "== What comes back"
"${SSH[@]}" "$HOST" "ls -l $OUTDIR_REMOTE/*.exe $( [ "$CHM_BACK" = 1 ] && echo "$(dirname "$(dirname "$OUTDIR_REMOTE")")/docs/out/FinalForge.chm" )"
mkdir -p "$OUT"
rsync -av -e "ssh -o BatchMode=yes -o LogLevel=ERROR" "$HOST:$OUTDIR_REMOTE/" "$OUT/"
[ "$CHM_BACK" = 1 ] && rsync -av -e "ssh -o BatchMode=yes -o LogLevel=ERROR" "$HOST:$(dirname "$(dirname "$OUTDIR_REMOTE")")/docs/out/FinalForge.chm" "$OUT/"
echo "Installer: $(ls "$OUT"/*.exe)"
