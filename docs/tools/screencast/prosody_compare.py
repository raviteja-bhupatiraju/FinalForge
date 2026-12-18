#!/usr/bin/env python3
"""Objective comparison of the earlier pipeline and each prosody step (runs on dn1).
    python prosody_compare.py OUT_DIR VOICE SPEED
Variants: old (whole paragraph in one call, fixed 0.30 s gaps), segments (per sentence/clause, punctuation pauses, trimmed, faded),
full (segments + de-esser/high-shelf/compressor).  Prints the pause distribution, pitch variation, high-band energy and loudness range."""
import subprocess, sys
from pathlib import Path
import numpy as np, soundfile as sf
sys.path.insert(0, str(Path(__file__).resolve().parent))
import voice, audition

def hf_share(a, sr=24000):
    sp = np.abs(np.fft.rfft(a * np.hanning(len(a)))) ** 2; fr = np.fft.rfftfreq(len(a), 1 / sr)
    return float(sp[fr > 5500].sum() / sp.sum())

def main():
    out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
    name, speed = sys.argv[2], float(sys.argv[3]); sc = Path.home() / "screencast"
    P = audition.PARA
    base = voice.Narrator({"name": name, "speed": speed, "filter": ""}, "ide", sc / "models", sc / "cache" / "cmp")
    k = base._kokoro(); lang = "en-us"
    old = []
    for s in __import__("re").split(r"(?<=[.!?])\s+", P):
        a, _ = k.create(s, voice=name, speed=speed, lang=lang); old += [a, np.zeros(int(24000 * 0.30), dtype=np.float32)]
    old = np.concatenate(old[:-1]); sf.write(out / "compare_old.wav", old, 24000, subtype="PCM_16")
    seg = base.render(P); sf.write(out / "compare_segments.wav", seg, 24000, subtype="PCM_16")
    full = voice.Narrator({"name": name, "speed": speed}, "ide", sc / "models", sc / "cache" / "cmp"); w = full.wav(P)
    Path(out / "compare_full.wav").write_bytes(Path(w).read_bytes())
    for v in ("old", "segments", "full"):
        f = out / f"compare_{v}.wav"; a, sr = sf.read(str(f)); a = a.astype(np.float32); ps = audition.pauses(a)
        med, sd, sst = audition.pitch(f)
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", str(f), "-c:a", "libmp3lame", "-q:a", "2", str(f.with_suffix(".mp3"))])
        print(f"{v:<9} sec={len(a)/sr:5.1f} wpm={len(P.split())/(len(a)/sr)*60:4.0f} pauses={len(ps)} mean={np.mean(ps):.2f} p90={np.percentile(ps,90):.2f} "
              f"f0sd_st={sst:.2f} hf5.5k={hf_share(a)*100:.2f}% lra={audition.lra(f)}")
if __name__ == "__main__": main()
