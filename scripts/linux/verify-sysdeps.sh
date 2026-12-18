#!/usr/bin/env bash
# Checks every package name of the IDE's dependency table (crates/forge-kit/src/sysdeps/deps.rs)
# against the real package databases in rootless podman containers.
#   scripts/linux/verify-sysdeps.sh [table.tsv]      (default: dumps it with cargo test)
# Prints one line per missing package; exit 1 when any is missing.
set -u
here=$(cd "$(dirname "$0")/../.." && pwd)
tsv=${1:-}
if [ -z "$tsv" ]; then
  tsv=$(mktemp)
  (cd "$here" && SYSDEPS_DUMP="$tsv" CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target-linux} cargo test -p final-forge --lib -- sysdeps::deps::tests::dump_table >/dev/null 2>&1) || { echo "could not dump the table" >&2; exit 2; }
fi
declare -A image=(
  [apt]=docker.io/library/debian:stable
  [dnf]=registry.fedoraproject.org/fedora:latest
  [pacman]=quay.io/toolbx/arch-toolbox:latest
  [zypper]=registry.opensuse.org/opensuse/tumbleweed:latest
  [apk]=docker.io/library/alpine:3.20
)
declare -A prep=(
  [apt]='apt-get update -qq >/dev/null 2>&1'
  [dnf]='dnf -q makecache >/dev/null 2>&1'
  [pacman]='pacman -Sy --noconfirm >/dev/null 2>&1'
  [zypper]='zypper -n ref >/dev/null 2>&1'
  [apk]='apk update >/dev/null 2>&1'
)
declare -A probe=(
  [apt]='apt-cache policy "$p" 2>/dev/null | grep -q "Candidate: [^(]"'
  [dnf]='! dnf install --assumeno "$p" 2>&1 | grep -q "No match for argument"'
  [pacman]='pacman -Si "$p" >/dev/null 2>&1 || pacman -Sg "$p" 2>/dev/null | grep -q .'
  [zypper]='zypper -n search -x --provides "$p" >/dev/null 2>&1'
  [apk]='[ -n "$(apk search -e "$p" 2>/dev/null)" ] || [ -n "$(apk search -e --provides "$p" 2>/dev/null)" ]'
)
bad=0
for pm in apt dnf pacman zypper apk; do
  # Tabs to spaces: the package list is the rest of the line (dash and busybox have no $'\t').
  grep -P "^$pm\t" "$tsv" | tr '\t' ' ' > "/tmp/sysdeps-$pm.tsv" || continue
  script='set -u; '"${prep[$pm]}"'; while read -r m key kind names; do
    [ "$kind" = manual ] && continue
    found=0; missing=""
    for p in $names; do if '"${probe[$pm]}"'; then found=$((found+1)); else missing="$missing $p"; fi; done
    if [ "$kind" = all ] && [ -n "$missing" ]; then echo "MISSING $m $key:$missing"; fi
    if [ "$kind" = first ] && [ "$found" = 0 ]; then echo "MISSING $m $key: none of $names"; fi
    [ "$kind" = first ] && [ "$found" != 0 ] && echo "ok-first $m $key: $found of $names"
  done < /tmp/sysdeps.tsv'
  out=$(timeout 900 podman run --rm --memory 8g -v "/tmp/sysdeps-$pm.tsv:/tmp/sysdeps.tsv:ro" "${image[$pm]}" sh -c "$script" 2>&1 | sed 's/\r$//')
  echo "== $pm (${image[$pm]})"
  echo "$out" | grep -E '^(MISSING|ok-first)' || true
  echo "$out" | grep -q '^MISSING' && bad=1
done
exit $bad
