# dn1-readme-shots: the README's screenshots, native Linux build on dn1

Takes the seven images of `README.md` (`docs/src/images/readme/*.png`) with the native Linux build (GTK widgetset, no
Wine), at most 880 px wide at 1x (1760 px at 2x, shown at half width) so GitHub never shrinks them. Images are never scaled: each scene picks a window size, and wide
scenes (diagrams, the gallery, the Bindings Manager) are cropped to a region instead.

```text
# on the host: sync the source, then build on dn1 (own target dirs)
cd /mnt/c/Code/FinalForge && dn1-build check
ssh dn1 'bash -s' <<'EOF'
source ~/rs-env.sh
rsync -a --delete --exclude target --exclude target-win --exclude dist ~/code/FinalForge/ ~/code/FinalForge-shots/
cd ~/code/FinalForge-shots
CARGO_TARGET_DIR=~/code/targets/FinalForge-shots cargo build --release -p final-forge --features tui
CARGO_TARGET_DIR=~/code/targets/FinalForge-shots-data cargo build --release --manifest-path packages/data/Cargo.toml
bash ~/shots-readme/tools/dn1-readme-shots/design-libs.sh      # libccl_design_ccl_{net,charts}.so
mkdir -p ~/shots-readme/bin && cp ~/code/targets/FinalForge-shots/release/final-forge \
  ~/code/targets/FinalForge-shots-data/release/libccl_data.so ~/code/targets/FinalForge-shots-design/release/*.so ~/shots-readme/bin/
# the Craw form designer needs `craw` (its language server) on PATH: lib.sh puts ~/shots-readme/bin/tools first
mkdir -p ~/shots-readme/bin/tools && ln -sf ~/code/targets/Craw-test/debug/craw ~/shots-readme/bin/tools/craw
EOF
# copy the scripts over and run them (DISPLAY is set to a private Xvnc by lib.sh, never :7)
rsync -a docs/tools/dn1-readme-shots docs/tools/dn1-shots dn1:shots-readme/tools/
ssh dn1 'SCALE=2 OUT=~/shots-readme/out2x bash ~/shots-readme/tools/dn1-readme-shots/shots.sh'   # or: shots.sh ide-overview
rsync -a dn1:shots-readme/out2x/{ide-overview,designer-gallery,class-diagram,bindings-manager,data-diagram,craw-form-designer,terminal-ide}.png docs/src/images/readme/
```

- **2x (HiDPI):** the README images are taken with `SCALE=2`: the Xvnc screen is doubled, the IDE runs with
  `GDK_SCALE=2 GDK_DPI_SCALE=1`, so GTK and CCL's self-painted parts (designer, diagrams, icons) render at twice the
  pixels, and crops (given in 1x pixels in `shots.sh`) are doubled. README.md shows them with `<img width>` at half
  their pixel width, so the layout matches the 1x images. `SCALE=1` (the default) gives 1x images.
- **Window size:** set through the window manager (`xdotool windowsize`), not the IDE's `window` command, which would
  leave "Window WxH." in the status bar.
- **Display:** `lib.sh` starts its own `Xvnc` on the first free `:N` from 100 and an `openbox`, and stops exactly those
  PIDs at the end (`$WORK/pids.txt` lists them). The terminal IDE runs in a private tmux server (`tmux -L ffshots-tui-*`)
  and is rendered by `render-tui.py` (cells of 8 x 17 px, DejaVu Sans Mono 13 px).
- **Isolation:** each IDE start gets a fresh `HOME` under `$WORK` (settings in `$HOME/.config/final-forge`; cargo and
  rustup stay the real ones). Projects are copies under `/tmp/Projects` so visible paths are neutral.
- **Nothing is deleted:** `$WORK` (`/tmp/ff-readme-shots/run-*`: profiles, raw captures, `*-full.png`, logs) and
  `/tmp/Projects` stay for you to remove. Each image's uncropped window is kept as `<name>-full.png` in `$OUT`.
- **Driving:** `--stdin-commands` through a FIFO (`send "exec Class Diagram"`); capture with ImageMagick
  `import -window` (the client area, no frame), crops with `convert -crop` (no resize). Final PNGs are recompressed
  losslessly with Pillow (`optimize=True`).
- Window sizes and crops are at the top of each scene in `shots.sh`; `NARROW` sets the dock widths of the 880-px IDE.
