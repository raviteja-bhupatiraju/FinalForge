#!/bin/bash
# Tests for rules.sh: bash scripts/split/rules_test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)

# (a) the real tree passes, and says so
out=$(bash "$here/rules.sh" "$root") || { echo "FAIL (a): real tree reported violations:"; echo "$out"; exit 1; }
echo "$out" | grep -q "no violations" || { echo "FAIL (a): missing 'no violations'"; echo "$out"; exit 1; }

# (b) and (c): a language naming the shell, and a language naming a language
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mk() { mkdir -p "$d/$1"; printf '[package]\nname = "%s"\nversion = "0.1.0"\n\n[dependencies]\n%s\n' "$1" "$2" > "$d/$1/Cargo.toml"; }
mk forge-core ''
mk forge-shell 'forge-lang-x = { path = "../forge-lang-x" }'
mk forge-lang-x 'forge-shell = { path = "../forge-shell" }'
mk forge-lang-y 'forge-lang-x = { path = "../forge-lang-x" }
serde = "1"'
mk forge-lang-z 'final-forge = { path = "../final-forge" }'
mk final-forge ''
mk forge-lang-ok 'forge-core = { path = "../forge-core" }'
set +e; out=$(bash "$here/rules.sh" "$d"); rc=$?; set -e
[ "$rc" = 1 ] || { echo "FAIL (b): expected exit 1, got $rc"; echo "$out"; exit 1; }
echo "$out" | grep -q "forge-shell -> forge-lang-x" || { echo "FAIL (b): the shell naming a language is not reported"; echo "$out"; exit 1; }
echo "$out" | grep -q "forge-lang-z -> final-forge" || { echo "FAIL (b2): a language naming the top crate is not reported"; echo "$out"; exit 1; }
if echo "$out" | grep -q "forge-lang-x -> forge-shell"; then echo "FAIL: a language depending on the shell is the design, not a violation"; echo "$out"; exit 1; fi
echo "$out" | grep -q "forge-lang-y -> forge-lang-x" || { echo "FAIL (c): language dependency not named"; echo "$out"; exit 1; }
if echo "$out" | grep -q "forge-lang-ok"; then echo "FAIL: a legal dependency was reported"; echo "$out"; exit 1; fi

# (d) a layer-only violation: forge-sql (layer 6) names forge-langs (layer 10), which no forbid pattern covers
d2=$(mktemp -d); trap 'rm -rf "$d" "$d2"' EXIT
mk2() { mkdir -p "$d2/$1"; printf '[package]\nname = "%s"\nversion = "0.1.0"\n\n%s\n' "$1" "$2" > "$d2/$1/Cargo.toml"; }
mk2 forge-langs ''
mk2 forge-sql $'[dependencies]\nforge-langs = { path = "../forge-langs" }'
set +e; out=$(bash "$here/rules.sh" "$d2"); rc=$?; set -e
[ "$rc" = 1 ] && echo "$out" | grep -q "forge-sql -> forge-langs (layer 10 is above layer 6)" || { echo "FAIL (d): layer-only violation"; echo "$out"; exit 1; }

# (e) forbid globs are not expanded against file names in the current directory
d3=$(mktemp -d); trap 'rm -rf "$d" "$d2" "$d3"' EXIT
mkdir -p "$d3/cwd" "$d3/tree"; touch "$d3/cwd/forge-lang-q"
mkt() { mkdir -p "$d3/tree/$1"; printf '[package]\nname = "%s"\nversion = "0.1.0"\n\n%s\n' "$1" "$2" > "$d3/tree/$1/Cargo.toml"; }
mkt forge-lang-w ''
mkt forge-lang-v $'[dependencies]\nforge-lang-w = { path = "../forge-lang-w" }'
set +e; out=$(cd "$d3/cwd" && bash "$here/rules.sh" "$d3/tree"); rc=$?; set -e
[ "$rc" = 1 ] && echo "$out" | grep -q "forge-lang-v -> forge-lang-w (forbidden: forge-lang-\*)" || { echo "FAIL (e): glob expanded against the working directory"; echo "$out"; exit 1; }

# (f) other ways of writing a dependency are seen: renamed, dotted key, quoted key, commented header, own table
d4=$(mktemp -d); trap 'rm -rf "$d" "$d2" "$d3" "$d4"' EXIT
mk4() { mkdir -p "$d4/$1"; printf '[package]\nname = "%s"\nversion = "0.1.0"\n\n%s\n' "$1" "$2" > "$d4/$1/Cargo.toml"; }
mk4 final-forge ''
mk4 forge-lang-r $'[dependencies]\nshell = { package = "final-forge", path = "../final-forge" }'
mk4 forge-lang-s $'[dependencies]\nfinal-forge.path = "../final-forge"'
mk4 forge-lang-t $'[dependencies] # the shell, by mistake\n"final-forge" = { path = "../final-forge" }'
mk4 forge-lang-u $'[dependencies.final-forge]\npath = "../final-forge"'
mk4 forge-lang-n $'[dependencies.shell]\npackage = "final-forge"\npath = "../final-forge"'
set +e; out=$(bash "$here/rules.sh" "$d4"); rc=$?; set -e
for l in r s t u n; do
    echo "$out" | grep -q "^forge-lang-$l -> final-forge" || { echo "FAIL (f): forge-lang-$l not reported"; echo "$out"; exit 1; }
done
echo "rules_test: ok"
