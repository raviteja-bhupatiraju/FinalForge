#!/bin/bash
# The Net and Charts design-time libraries (libccl_design_ccl_{net,charts}.so) beside the IDE, made as
# scripts/package-linux.sh makes them, so the Tool Palette is complete and the IDE builds no package at start.
source ~/rs-env.sh
ROOT=${REPO:-$HOME/code/FinalForge-shots}
for pkg in net charts; do
  d=$HOME/shots-readme/design/ccl-$pkg; mkdir -p "$d/src"
  cat > "$d/Cargo.toml" <<TOML
[package]
name = "ccl-design-ccl-$pkg"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
ccl = { path = "$ROOT/crates/ccl", default-features = false }
ccl-$pkg = { path = "$ROOT/packages/$pkg" }

[patch.crates-io]
ccl = { path = "$ROOT/crates/ccl" }

[workspace]
TOML
  printf '//! Made like scripts/package-linux.sh.\nccl::design_package!(ccl_%s::register_classes);\n' "$pkg" > "$d/src/lib.rs"
  cp "$ROOT/packages/$pkg/Cargo.lock" "$d/Cargo.lock" 2>/dev/null
  (cd "$d" && CARGO_TARGET_DIR=$HOME/code/targets/FinalForge-shots-design cargo build --release --offline --message-format=short) ||
    (cd "$d" && CARGO_TARGET_DIR=$HOME/code/targets/FinalForge-shots-design cargo build --release --message-format=short)
done
