#!/bin/bash
# Builds and tests every polyglot sample (Linux; macOS should do too):
#
#   ./test-all.sh
#
# Needs cargo; Zig 0.17, Nim 2.2 (nimble), Python 3 with pytest, Node.js and
# Lua 5.4 and/or 5.5 for the parts that use them: a part whose tools are missing is
# skipped.  CCL_RUNTIME=<a CCL runtime folder> also builds and checks the
# Nim and Zig applications (see nim-app/README.md).
cd "$(dirname "$0")" || exit 1
passed=()
failed=()
skipped=()

have() {
    for t in "$@"; do command -v "$t" >/dev/null || return 1; done
}

# run <name> <folder> <needed tools> -- <command...>
run() {
    local name=$1 dir=$2
    shift 2
    local tools=()
    while [ "$1" != "--" ]; do tools+=("$1"); shift; done
    shift
    if ! have "${tools[@]}"; then
        skipped+=("$name (needs ${tools[*]})")
        return
    fi
    echo "== $name"
    if (cd "$dir" && "$@"); then passed+=("$name"); else failed+=("$name"); fi
}

run "showcase (Rust + Zig + Nim)" showcase cargo -- cargo test
run "rustkit (Rust for Nim and Zig)" rustkit cargo -- cargo test
if [ -n "$CCL_RUNTIME" ]; then
    libs=$(sed 's/-l//g' "$CCL_RUNTIME/lib/native-libs.txt" 2>/dev/null)
    # (On Windows the runtime is a DLL: the program needs none of rustc's libraries.)
    case "$libs" in *.lib*) libs= ;; esac
    run "nim-app (Nim calls Rust)" nim-app nim nimble cargo -- sh -c 'nimble selftest -y'
    run "zig-app (Zig calls Rust)" zig-app zig cargo -- zig build selftest "-Dccl=$CCL_RUNTIME" ${libs:+"-Dccl-libs=$libs"}
else
    skipped+=("nim-app, zig-app (set CCL_RUNTIME)")
fi
run "Python extension in Nim (nimpy)" extensions/python-nim nim nimble python3 -- nimble test -y
run "Python extension in Zig (C API)" extensions/python-zig zig python3 -- zig build test
run "Node.js addon in Nim (N-API)" extensions/node-nim nim nimble node -- nimble test -y
run "Node.js addon in Zig (N-API)" extensions/node-zig zig node -- zig build test
# Lua: the Zig and Nim modules are tested with every Lua 5.5 and 5.4 found;
# the Rust one is built once per Lua (mlua's lua54 or lua55 feature).
lua55=$(command -v lua5.5 || command -v lua55)
lua54=$(command -v lua5.4 || command -v lua54)
run "Lua 5.4 module in Rust (mlua)" extensions/lua-rust cargo lua5.4 -- cargo test
run "Lua 5.5 module in Rust (mlua)" extensions/lua-rust cargo lua5.5 -- cargo test --no-default-features --features lua55
if [ -n "$lua55$lua54" ]; then
    run "Lua module in Zig (C API)" extensions/lua-zig zig -- zig build test
    run "Lua module in Nim (C API)" extensions/lua-nim nim nimble -- nimble test -y
else
    skipped+=("Lua modules in Zig and Nim (needs lua5.4 or lua5.5)")
fi

echo
for p in "${passed[@]}"; do echo "passed:  $p"; done
for s in "${skipped[@]}"; do echo "skipped: $s"; done
for f in "${failed[@]}"; do echo "FAILED:  $f"; done
[ ${#failed[@]} -eq 0 ]
