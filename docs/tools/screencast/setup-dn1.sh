#!/bin/bash
# One-time setup on dn1 (idempotent).  Installed on 2026-12-03:
#   apt:  espeak-ng tesseract-ocr         (tesseract only for the optional `wait-text` step)
#   pip (venv ~/screencast-venv): kokoro-onnx soundfile numpy pillow  (+ onnxruntime, phonemizer, espeakng-loader)
#   models (~/screencast/models, 350 MB): kokoro-v1.0.onnx, voices-v1.0.bin  (github.com/thewh1teagle/kokoro-onnx, release model-files-v1.0)
# Not Kokoro's own `kokoro` package: it pulls spaCy/thinc, which does not build on Python 3.13; kokoro-onnx runs the same
# Kokoro-82M weights on onnxruntime (CPU).
set -e
command -v espeak-ng >/dev/null || sudo apt-get install -y espeak-ng
command -v tesseract >/dev/null || sudo apt-get install -y tesseract-ocr || true
[ -d ~/screencast-venv ] || python3 -m venv ~/screencast-venv
~/screencast-venv/bin/pip install -q kokoro-onnx soundfile numpy pillow
mkdir -p ~/screencast/models ~/screencast/bin
cd ~/screencast/models
B=https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0
[ -s kokoro-v1.0.onnx ] || curl -sL -o kokoro-v1.0.onnx $B/kokoro-v1.0.onnx
[ -s voices-v1.0.bin ] || curl -sL -o voices-v1.0.bin $B/voices-v1.0.bin
echo "setup ok"
