#!/bin/bash
# Performance benchmarks for large projects, on the build server (optimized profile).
#
#   ~/.local/bin/rrl dn1 perf 'scripts/perf/run.sh [perf_bench options]'
#
# Builds the `perf_bench` example (profile fastrel: release settings without LTO), generates a
# synthetic 20k-file workspace, huge files and a git repository in a scratch folder (deleted at the
# end), runs every section and prints a table.  Real trees to walk and search: --real PATH.
# Uses the shared build cache, and keeps the data under $HOME/scratch/rs-perf.
set -e
cd "$(dirname "$0")/../.."
FF_SRC=${FF_SRC:-$(pwd)}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$FF_SRC/target}
cargo build --profile fastrel -p final-forge --example perf_bench 2>&1 | tail -3
SCRATCH=${PERF_SCRATCH:-$HOME/scratch/rs-perf}
mkdir -p "$(dirname "$SCRATCH")"
BIN=$CARGO_TARGET_DIR/fastrel/examples/perf_bench
ulimit -n 65536 2>/dev/null || true
"$BIN" --scratch "$SCRATCH" --real "$FF_SRC" --real "$(ls -d $HOME/.cargo/registry/src/* | head -1)" "$@"
rm -rf "$SCRATCH"
