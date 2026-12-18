#!/bin/bash
# Builds the Windows stand-ins for cargo, git and curl (shims/) on dn1 and puts them into ~/code/shot-bin, which the
# screenshot scripts put on the Wine IDE's PATH (WINEPATH).  Run ON dn1 from the repository copy.
export PATH=$(ls -d /usr/lib/llvm-*/bin | sort -V | tail -1):$HOME/.cargo/bin:$HOME/.local/bin:$PATH
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p ~/code/shot-shims ~/code/shot-bin
rsync -a --delete --exclude target "$here/shims/" ~/code/shot-shims/
cd ~/code/shot-shims
env -u RUSTC_WRAPPER CARGO_TARGET_DIR=$HOME/code/shot-shims/target cargo xwin build --release --target x86_64-pc-windows-msvc 2>&1 | tail -3
out=target/x86_64-pc-windows-msvc/release
cp $out/cargo.exe ~/code/shot-bin/cargo.exe
cp $out/git.exe ~/code/shot-bin/git.exe
cp $out/git.exe ~/code/shot-bin/curl.exe
# More host tools, for Check Environment only (shot-bin-env): the same bridge under their names.
mkdir -p ~/code/shot-bin-env
for t in rustc rust-analyzer nim zig python ssh; do cp $out/git.exe ~/code/shot-bin-env/$t.exe; done
ls -la ~/code/shot-bin
