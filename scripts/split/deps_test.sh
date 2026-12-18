#!/bin/bash
# Fixture test for deps.sh: bash scripts/split/deps_test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir -p "$d/src/b" "$d/src/e" "$d/src/f"
cat > "$d/src/a.rs" <<'RS'
//! Doc mention of crate::zzz must not count.
use crate::b::X;
use crate::{c, d::Y};
use crate::{self, e};
/* a block comment naming crate::blockc
   over two lines, crate::blockd */
// crate::yyy in a comment does not count either
RS
cat > "$d/src/b/mod.rs" <<'RS'
pub fn f() { crate::c::z(); }
RS
echo 'pub fn z() {}' > "$d/src/c.rs"
# a "/*" in a string literal opens no comment: the reference after it, past a later "*/", still counts
cat > "$d/src/g.rs" <<'RS'
const GLOB: &str = "src/*";
fn k() { crate::c::z(); }
const END: &str = "*/";
RS
# a module with both a file and a folder (like src/layout.rs + src/layout/): one module, both read, counted once
echo 'pub fn g() { crate::c::z(); }' > "$d/src/e.rs"
echo 'pub fn h() { crate::b::q(); }' > "$d/src/e/inner.rs"
# a folder with no .rs file at all (like crates/final-forge/src/vsctheme/): must not hang or fail
echo 'pub mod a; pub mod b; pub mod c;' > "$d/src/lib.rs"

got=$(timeout 10 bash "$here/deps.sh" "$d/src" </dev/null) || { echo "FAIL: deps.sh failed or hung (empty folder?)"; exit 1; }
want=$'a b 1\na c 1\na d 1\na e 1\nb c 1\ne b 1\ne c 1\ng c 1'
[ "$got" = "$want" ] || { echo "FAIL pairs"; echo "got:"; echo "$got"; echo "want:"; echo "$want"; exit 1; }

top=$(timeout 10 bash "$here/deps.sh" "$d/src" --top </dev/null | grep '^inbound ')
echo "$top" | grep -qx 'inbound c 4' || { echo "FAIL: c should have 4 inbound"; echo "$top"; exit 1; }
echo "$top" | grep -qx 'inbound a 0' || { echo "FAIL: a should have 0 inbound"; echo "$top"; exit 1; }
echo "$top" | grep -qx 'inbound e 1' || { echo "FAIL: e (file+folder) listed once with 1 inbound"; echo "$top"; exit 1; }
[ "$(echo "$top" | grep -c '^inbound e ')" = 1 ] || { echo "FAIL: e listed twice"; exit 1; }
echo "deps_test: ok"
