#!/usr/bin/env bash
# Verifies the Craw Tour: every solution runs clean and prints exactly its
# expected/ output, and every lesson (exercises unsolved) runs without a
# failure and reports its exercises as [SKIPPED].
#
#   scripts/verify.sh                run everything with the interpreter
#   scripts/verify.sh --compiled     also run the portable solutions with `craw run`
#   scripts/verify.sh --update       rewrite expected/ from the solutions
#
# Needs `craw` (and rustc for --compiled and lesson 18) on the PATH, or set
# CRAWLER="/path/to/craw repl" CRAW=/path/to/craw (CRAWLER is split at spaces).
set -u
cd "$(dirname "$0")/.."
read -ra CRAWLER <<<"${CRAWLER:-craw repl}"
CRAW=${CRAW:-craw}
mode=${1:-}
fail=0
say() { printf '%s\n' "$*"; }

# Lessons whose own text says they run with `craw run` (tour.toml: run = "craw").
compiled_only="lesson18_rust_interop"
# Lessons that use features the compiler does not support yet (see README.md,
# "Known limits"); --compiled skips them.
interpreter_only="lesson11_templates_macros lesson13_generators lesson20_capstone_snake"

stems=$(sed -n 's|^file = "lessons/\(.*\)\.craw"|\1|p' tour.toml)
mkdir -p expected
for stem in $stems; do
  if [[ " $compiled_only " == *" $stem "* ]]; then run=("$CRAW" run); else run=("${CRAWLER[@]}"); fi
  # --- the solution
  out=$(cd solutions && "${run[@]}" "$stem.craw" 2>/dev/null); rc=$?
  if [ "$mode" = "--update" ]; then printf '%s\n' "$out" > "expected/$stem.out"; fi
  if [ $rc -ne 0 ] || grep -q '^\[FAILED\]\|^\[SKIPPED\]' <<<"$out"; then
    say "FAIL  solutions/$stem.craw (exit $rc)"; fail=1
  elif [ "$(printf '%s\n' "$out")" != "$(cat "expected/$stem.out")" ]; then
    say "FAIL  solutions/$stem.craw: output differs from expected/$stem.out"; fail=1
  else
    say "ok    solutions/$stem.craw"
  fi
  # --- the lesson as shipped: exercises unsolved
  out=$(cd lessons && "${run[@]}" "$stem.craw" 2>/dev/null); rc=$?
  if [ $rc -ne 0 ] || grep -q '^\[FAILED\]' <<<"$out" || ! grep -q '^\[SKIPPED\]' <<<"$out"; then
    say "FAIL  lessons/$stem.craw (exit $rc; expected no [FAILED] and some [SKIPPED])"; fail=1
  else
    say "ok    lessons/$stem.craw ($(grep -c '^\[SKIPPED\]' <<<"$out") exercises to do)"
  fi
  # --- the solution compiled
  if [ "$mode" = "--compiled" ] && [[ " $compiled_only $interpreter_only " != *" $stem "* ]]; then
    out=$(cd solutions && "$CRAW" run "$stem.craw" 2>/dev/null); rc=$?
    if [ $rc -ne 0 ] || [ "$(printf '%s\n' "$out")" != "$(cat "expected/$stem.out")" ]; then
      say "FAIL  solutions/$stem.craw compiled (exit $rc)"; fail=1
    else
      say "ok    solutions/$stem.craw compiled"
    fi
  fi
done
exit $fail
