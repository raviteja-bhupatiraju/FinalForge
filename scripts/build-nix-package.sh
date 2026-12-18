#!/usr/bin/env bash
# Builds Final Forge's Nix package (flake.nix, nix/package.nix) and reports what came out.
#
#   scripts/build-nix-package.sh [options]
#
# What it does, in order (each step only when asked for or needed):
#   source    makes a clean snapshot of the repository (no target*, dist, docs/out, installer/stage: gigabytes that a
#             `path:` flake would copy into the store); a Git checkout without build folders is used as it is
#   update    --update         nix flake update (refreshes flake.lock, which is written back into the repository)
#   build     nix build .#<attr>   (--profile fast: .#fast; --attr NAME: any package of the flake)
#   dev shell --dev-shell      builds the closure of `nix develop` (devShells.default)
#   check     --check          builds the flake's check (the built package starts: --version, files beside the executable)
#   report    the result path and size, `nix path-info -Sh` (closure size) and the biggest members of the closure
#   cache     --cache URI      nix copy --to URI  (s3://..., ssh-ng://host, file:///dir, https://...)
#   bundle    --bundle         exports the closure with nix-store --export to dist/nix/<name>.nar (import it elsewhere with
#                              `nix-store --import < file`); with --bundler REF also `nix bundle` (a single executable)
#
# Options:
#   --profile ship|fast   ship (default): the release profile of Cargo.toml (fat LTO, one codegen unit: slow);
#                         fast: thin LTO and 16 codegen units, for iterating
#   --attr NAME           the package to build: default, fast, with-toolchain (the user-facing tools on the END of PATH),
#                         ide, data, capi, help, design-net, design-charts
#   --system SYSTEM       x86_64-linux (default: this machine's) or aarch64-linux (needs a builder for it)
#   --no-link             do not create the ./result link (the store path is still printed)
#   --out-link PATH       the result link (default ./result)
#   --dev-shell           also build the development shell
#   --check               also run the check
#   --update              update flake.lock first
#   --cache URI           copy the closure to a binary cache or another store
#   --bundle              export the closure as a .nar bundle (--bundle-out DIR, default dist/nix)
#   --bundler REF         with --bundle: also `nix bundle --bundler REF` (for example github:NixOS/bundlers)
#   --builders SPEC       pass --builders SPEC to nix build (distributed builds: 'ssh-ng://host x86_64-linux')
#   --remote HOST         build on HOST (an ssh host): syncs the source there (rsync), runs this script there with the
#                         other options, and shows the result; the closure stays in HOST's store
#   --remote-dir DIR      the source folder on HOST (default ~/code/FinalForge-nix)
#   --fetch               after --remote: copy the closure back into this machine's store (needs nix here)
#   --nix-prefix CMD      a command that every nix call runs under (a user-namespace wrapper on a host without /nix)
#   --max-jobs N          nix build --max-jobs N
#   --dry-run             print what would run, run nothing
#   -h, --help            this text
#
# The Rust dependencies are vendored from the Cargo.lock files (cargoLock.lockFile), so there is no vendor hash to fix and
# no network is needed after the sources are fetched.  Toolchains (cargo, rustc, rust-analyzer, gdb) are not part of
# the package; --attr with-toolchain appends them to the wrapper's PATH.
#
# Examples:
#   scripts/build-nix-package.sh                                  # ship build, ./result
#   scripts/build-nix-package.sh --profile fast --check           # quick build and the smoke check
#   scripts/build-nix-package.sh --remote dn1 --profile fast      # build on dn1
#   scripts/build-nix-package.sh --no-link --cache ssh-ng://store.example --bundle
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE=ship; ATTR=""; SYSTEM=""; NO_LINK=0; OUT_LINK="result"; DEV_SHELL=0; CHECK=0; UPDATE=0
CACHE=""; BUNDLE=0; BUNDLE_OUT=""; BUNDLER=""; BUILDERS=""; REMOTE=""; REMOTE_DIR="~/code/FinalForge-nix"; FETCH=0
NIX_PREFIX="${FINAL_FORGE_NIX_PREFIX:-}"; MAX_JOBS=""; DRY=0; IN_PLACE=0

die() { echo "build-nix-package: $*" >&2; exit 1; }
say() { echo "== $*"; }
need_arg() { [ $# -ge 2 ] || die "$1 needs a value (see --help)"; }

ARGS=("$@")
while [ $# -gt 0 ]; do
  case "$1" in
    --profile) need_arg "$@"; PROFILE="$2"; shift ;;
    --attr) need_arg "$@"; ATTR="$2"; shift ;;
    --system) need_arg "$@"; SYSTEM="$2"; shift ;;
    --no-link) NO_LINK=1 ;;
    --out-link) need_arg "$@"; OUT_LINK="$2"; shift ;;
    --dev-shell) DEV_SHELL=1 ;;
    --check) CHECK=1 ;;
    --update) UPDATE=1 ;;
    --cache) need_arg "$@"; CACHE="$2"; shift ;;
    --bundle) BUNDLE=1 ;;
    --bundle-out) need_arg "$@"; BUNDLE_OUT="$2"; shift ;;
    --bundler) need_arg "$@"; BUNDLER="$2"; shift ;;
    --builders) need_arg "$@"; BUILDERS="$2"; shift ;;
    --remote) need_arg "$@"; REMOTE="$2"; shift ;;
    --remote-dir) need_arg "$@"; REMOTE_DIR="$2"; shift ;;
    --fetch) FETCH=1 ;;
    --nix-prefix) need_arg "$@"; NIX_PREFIX="$2"; shift ;;
    --max-jobs) need_arg "$@"; MAX_JOBS="$2"; shift ;;
    --dry-run) DRY=1 ;;
    --in-place) IN_PLACE=1 ;;   # internal: the source folder is already clean (used by --remote)
    -h|--help) sed -n 2,50p "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
  shift
done
case "$PROFILE" in ship|fast) ;; *) die "--profile must be ship or fast" ;; esac
[ -n "$ATTR" ] || { [ "$PROFILE" = fast ] && ATTR=fast || ATTR=default; }
case "$ATTR" in default|final-forge|fast|with-toolchain|ide|data|capi|help|design-net|design-charts) ;; *) die "unknown --attr $ATTR (see --help)" ;; esac
[ -z "$BUNDLER" ] || BUNDLE=1

# What rsync leaves out: build output and tool folders (a checkout that was built in has gigabytes of them).
EXCLUDES=(--exclude='/target*' --exclude='/dist*' --exclude='/docs/out' --exclude='/installer/stage' --exclude='/result*'
          --exclude='/.git' --exclude='node_modules' --exclude='.zig-cache' --exclude='zig-out' --exclude='nimcache'
          --exclude='__pycache__' --exclude='/.craw' --exclude='/.forge' --exclude='*.log')

run() { if [ "$DRY" = 1 ]; then echo "+ $*"; else "$@"; fi; }

# ---- remote: sync, run there ----------------------------------------------------------------------------------------
if [ -n "$REMOTE" ] && [ "$IN_PLACE" = 0 ]; then
  command -v rsync >/dev/null || die "--remote needs rsync"
  quote() { printf "'%s'" "${1//\'/\'\\\'\'}"; }
  fwd=()
  skip=0
  for a in "${ARGS[@]}"; do
    if [ "$skip" = 1 ]; then skip=0; continue; fi
    case "$a" in --remote|--remote-dir) skip=1 ;; --fetch) ;; *) fwd+=("$a") ;; esac
  done
  rdir="${REMOTE_DIR#\~/}"
  say "sync $ROOT -> $REMOTE:$REMOTE_DIR"
  run ssh "$REMOTE" "mkdir -p $REMOTE_DIR"
  # flake.lock is the one file the remote side may rewrite (--update): it is fetched back below.
  run rsync -a --delete "${EXCLUDES[@]}" --exclude='/flake.lock' "$ROOT/" "$REMOTE:$REMOTE_DIR/"
  [ ! -f "$ROOT/flake.lock" ] || run rsync -a --ignore-existing "$ROOT/flake.lock" "$REMOTE:$REMOTE_DIR/flake.lock"
  cmd="cd \"\$HOME/$rdir\" && nice -n 19 bash scripts/build-nix-package.sh --in-place"
  for a in "${fwd[@]}"; do cmd+=" $(quote "$a")"; done
  say "build on $REMOTE"
  if [ "$DRY" = 1 ]; then echo "+ ssh $REMOTE 'bash -s' <<< $(printf '%q' "$cmd")"; exit 0; fi
  tmp="$(mktemp)"; trap 'rm -f "$tmp"' EXIT
  printf '%s\n' "$cmd" | ssh "$REMOTE" 'bash -s' | tee "$tmp"
  [ "${PIPESTATUS[1]}" = 0 ] || die "the build on $REMOTE failed"
  if [ "$UPDATE" = 1 ] || [ ! -f "$ROOT/flake.lock" ]; then rsync -a "$REMOTE:$REMOTE_DIR/flake.lock" "$ROOT/flake.lock" || true; fi
  if [ "$FETCH" = 1 ]; then
    path="$(sed -n 's/^RESULT=//p' "$tmp" | tail -1)"
    [ -n "$path" ] || die "--fetch: no result path in the remote output"
    say "copy $path from $REMOTE"
    nix --extra-experimental-features 'nix-command flakes' copy --from "ssh-ng://$REMOTE" "$path"
  fi
  exit 0
fi

# ---- nix ------------------------------------------------------------------------------------------------------------
NIX_PREFIX="${NIX_PREFIX/#\~/$HOME}"
# shellcheck disable=SC2206
PFX=($NIX_PREFIX)
NIX=("${PFX[@]}" nix)
if [ "$DRY" = 0 ]; then
  command -v "${PFX[0]:-nix}" >/dev/null || die "${PFX[0]:-nix} not found. Install Nix: https://nixos.org/download (or the Determinate installer: https://install.determinate.systems)"
  "${NIX[@]}" --version >/dev/null 2>&1 || die "'${NIX[*]} --version' fails"
  if "${NIX[@]}" show-config 2>/dev/null | grep -E '^experimental-features' | grep -q flakes; then :; else
    echo "note: flakes are not enabled in this Nix; using --extra-experimental-features for this run." >&2
    echo "      Enable them for good: echo 'experimental-features = nix-command flakes' >> ~/.config/nix/nix.conf" >&2
    NIX+=(--extra-experimental-features 'nix-command flakes')
  fi
  [ -n "$SYSTEM" ] || SYSTEM="$("${NIX[@]}" eval --impure --raw --expr builtins.currentSystem)"
else
  [ -n "$SYSTEM" ] || SYSTEM="$(uname -m)-linux"
fi
VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$ROOT/crates/final-forge/Cargo.toml" | head -1)"

# ---- source ---------------------------------------------------------------------------------------------------------
SRC="$ROOT"
if [ "$IN_PLACE" = 0 ]; then
  SRC="${FINAL_FORGE_NIX_SNAPSHOT:-${TMPDIR:-/tmp}/final-forge-nix-src-$(id -u)}"
  say "source snapshot $SRC"
  if [ "$DRY" = 1 ]; then echo "+ rsync -a --delete <excludes> $ROOT/ $SRC/"; else
    command -v rsync >/dev/null || die "rsync is needed for the source snapshot"
    mkdir -p "$SRC"; rsync -a --delete "${EXCLUDES[@]}" "$ROOT/" "$SRC/"
  fi
fi
FLAKE="path:$SRC"
cd "$SRC" 2>/dev/null || true

BUILD_FLAGS=(--print-build-logs --keep-going)
[ -z "$BUILDERS" ] || BUILD_FLAGS+=(--builders "$BUILDERS")
[ -z "$MAX_JOBS" ] || BUILD_FLAGS+=(--max-jobs "$MAX_JOBS")

# ---- update ---------------------------------------------------------------------------------------------------------
if [ "$UPDATE" = 1 ]; then
  say "nix flake update"
  run "${NIX[@]}" flake update --flake "$FLAKE"
fi

# ---- build ----------------------------------------------------------------------------------------------------------
LINK=(--no-link); [ "$NO_LINK" = 1 ] || LINK=(--out-link "$OUT_LINK")
say "nix build $FLAKE#packages.$SYSTEM.$ATTR"
START=$(date +%s)
if [ "$DRY" = 1 ]; then echo "+ ${NIX[*]} build $FLAKE#packages.$SYSTEM.$ATTR --print-out-paths ${BUILD_FLAGS[*]} ${LINK[*]}"; RESULT="/nix/store/<hash>-final-forge-$VERSION"
else
  RESULT="$("${NIX[@]}" build "$FLAKE#packages.$SYSTEM.$ATTR" --print-out-paths "${BUILD_FLAGS[@]}" "${LINK[@]}" | head -1)"
  [ -n "$RESULT" ] || die "nix build printed no store path"
fi
ELAPSED=$(( $(date +%s) - START ))

# ---- dev shell, check -----------------------------------------------------------------------------------------------
if [ "$DEV_SHELL" = 1 ]; then
  say "dev shell closure"
  run "${NIX[@]}" build "$FLAKE#devShells.$SYSTEM.default" --no-link "${BUILD_FLAGS[@]}"
fi
if [ "$CHECK" = 1 ]; then
  case "$ATTR" in
    fast) check=smoke-fast ;;
    default|final-forge) check=smoke ;;
    *) check="" ;;
  esac
  if [ -n "$check" ]; then
    say "check $check"
    run "${NIX[@]}" build "$FLAKE#checks.$SYSTEM.$check" --no-link "${BUILD_FLAGS[@]}"
  else
    echo "note: --check covers the default and fast packages; --attr $ATTR has none" >&2
  fi
fi

# ---- report ---------------------------------------------------------------------------------------------------------
say "result"
echo "RESULT=$RESULT"
echo "build time: ${ELAPSED}s"
if [ "$DRY" = 0 ]; then
  [ "$NO_LINK" = 1 ] || echo "link: $(pwd)/$OUT_LINK"
  echo "own size, then closure size (nix path-info -sh / -Sh):"
  "${NIX[@]}" path-info -sh "$RESULT"
  "${NIX[@]}" path-info -Sh "$RESULT"
  echo "largest members of the closure (own size):"
  "${NIX[@]}" path-info -rs "$RESULT" 2>/dev/null | sort -k2 -n -r | sed -n 1,8p | awk '{ printf "  %8.1f MiB  %s\n", $2/1048576, $1 }'
fi

# ---- cache, bundle --------------------------------------------------------------------------------------------------
if [ -n "$CACHE" ]; then
  say "copy the closure to $CACHE"
  run "${NIX[@]}" copy --to "$CACHE" "$RESULT"
fi
if [ "$BUNDLE" = 1 ]; then
  out="${BUNDLE_OUT:-$ROOT/dist/nix}"; [ "$DRY" = 1 ] || mkdir -p "$out"
  file="$out/final-forge-$VERSION-$SYSTEM-$ATTR.nar"
  say "export the closure to $file"
  if [ "$DRY" = 1 ]; then echo "+ nix-store --export \$(nix-store -qR $RESULT) > $file"; else
    # shellcheck disable=SC2046
    "${PFX[@]}" nix-store --export $("${PFX[@]}" nix-store -qR "$RESULT") > "$file"
    echo "bundle: $file ($(du -h "$file" | cut -f1)); import with: nix-store --import < $(basename "$file")"
  fi
  if [ -n "$BUNDLER" ]; then
    say "nix bundle --bundler $BUNDLER"
    run "${NIX[@]}" bundle --bundler "$BUNDLER" --out-link "$out/final-forge-bundle" "$FLAKE#packages.$SYSTEM.$ATTR"
  fi
fi

# ---- the lock file goes back into the repository ----------------------------------------------------------------------
if [ "$IN_PLACE" = 0 ] && [ "$DRY" = 0 ] && [ -f "$SRC/flake.lock" ] && ! cmp -s "$SRC/flake.lock" "$ROOT/flake.lock" 2>/dev/null; then
  cp "$SRC/flake.lock" "$ROOT/flake.lock"; echo "flake.lock written to $ROOT"
fi
say "done"
