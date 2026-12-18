#!/usr/bin/env bash
# Builds the $NAME shared library, copies it next to the examples, checks its
# exports and runs the tests and examples. Run from anywhere: ./build.sh
set -euo pipefail
cd "$(dirname "$0")"

case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) LIB=$ID.dll; WIN=1 ;;
  *) LIB=lib$ID.so; WIN=0 ;;
esac
mkdir -p build
cabal build "$NAME:flib:$ID"
# cabal puts the library deep in dist-newstyle; copy it next to the build scripts
found=$(find dist-newstyle -name "$LIB" -type f | head -n 1)
[ -n "$found" ] || { echo "cabal built no $LIB"; exit 1; }
cp "$found" "build/$LIB"
cp "build/$LIB" examples/c/
cp "build/$LIB" examples/python/

if [ "$WIN" = 0 ]; then
  echo "== exported symbols"
  EXPORTS=$(nm -D --defined-only "build/$LIB" | grep ' T $ID_' | sort -k3)
  echo "$EXPORTS"
  for sym in version add fib checksum word_count stats counter_new counter_next counter_free greet string_free; do
    grep -q " T $ID_$sym\$" <<<"$EXPORTS" || { echo "missing export: $ID_$sym"; exit 1; }
  done
  LINK="-Lexamples/c -l$ID -Wl,-rpath,\$ORIGIN"
  TESTLINK="-Lexamples/c -l$ID -Wl,-rpath,\$ORIGIN/../examples/c"
else
  LINK="examples/c/$LIB"
  TESTLINK="examples/c/$LIB"
fi
EXE=; [ "$WIN" = 1 ] && EXE=.exe

echo "== ABI test"
gcc -Wall -Wextra -Iinclude tests/abi_test.c $TESTLINK -o "tests/abi_test$EXE"
./tests/abi_test$EXE

echo "== C example"
gcc -Wall -Wextra -Iinclude examples/c/main.c $LINK -o "examples/c/main$EXE"
./examples/c/main$EXE

if command -v python3 >/dev/null; then
  echo "== Python example"
  python3 examples/python/use.py
fi
