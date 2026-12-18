#!/usr/bin/env python3
"""Voice audition (runs on dn1): the same paragraph in many voices, blends and speeds, with measurements.

    ~/screencast-venv/bin/python audition.py OUT_DIR [--quick]
Writes OUT_DIR/<voice>_<speed>.wav and .mp3 plus results.json / results.md (speaking rate, pause statistics, pitch
variation, loudness range).  Uses voice.Narrator, so the samples carry the full prosody engineering of the series."""
import json, subprocess, sys, re
from pathlib import Path
import numpy as np, soundfile as sf
sys.path.insert(0, str(Path(__file__).resolve().parent))
import voice

PARA = ("The Object Inspector shows the properties and events of the component you have selected. "
        "Every value that differs from the default is shown in bold, so you can see at a glance what you have changed. "
        "To edit a property, click its name, then click its value, type the new text, and press Enter. "
        "You will use the inspector for almost everything in the designer, because a form is a set of components, "
        "and each component is described by its properties.")
VOICES = ["af_heart", "af_bella", "af_nicole", "af_sarah", "am_adam", "am_michael", "bf_emma", "bm_george", "bm_lewis",
          "af_heart:0.6,af_sarah:0.4", "af_heart:0.5,bf_emma:0.5", "am_adam:0.6,am_michael:0.4", "af_nicole:0.6,af_heart:0.4"]
SPEEDS = [0.9, 0.95, 1.0]

def pauses(a, sr=voice.SR):
    """Silences longer than 0.12 s (frame RMS below -45 dB), in seconds."""
    fr = int(sr * 0.01); n = len(a) // fr
    rms = np.sqrt((a[:n * fr].reshape(n, fr) ** 2).mean(axis=1) + 1e-12); sil = 20 * np.log10(rms) < -45
    out, run = [], 0
    for s in sil:
        if s: run += 1
        else:
            if run * 0.01 >= 0.12: out.append(run * 0.01)
            run = 0
    return out

def pitch(path):
    try:
        import parselmouth
        snd = parselmouth.Sound(str(path)); p = snd.to_pitch(time_step=0.01, pitch_floor=70, pitch_ceiling=400)
        f = p.selected_array["frequency"]; f = f[f > 0]
        st = 12 * np.log2(f / np.median(f))
        return float(np.median(f)), float(f.std()), float(st.std())
    except Exception as e:
        return None, None, None

def lra(path):
    r = subprocess.run(["ffmpeg", "-nostats", "-i", str(path), "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True).stderr
    m = re.findall(r"LRA:\s+([\d.]+)", r)
    return float(m[-1]) if m else None

def main():
    out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
    voices = VOICES[:2] if "--quick" in sys.argv else VOICES
    global SPEEDS, PARA
    for i, x in enumerate(sys.argv):
        if x == "--text": PARA = Path(sys.argv[i + 1]).read_text().strip()
    for i, x in enumerate(sys.argv):
        if x == "--speeds": SPEEDS = [float(v) for v in sys.argv[i + 1].split(",")]
        if x == "--voices": voices = sys.argv[i + 1].split(";")
    prev = json.loads((out / "results.json").read_text()) if (out / "results.json").exists() and "--append" in sys.argv else []
    sc = Path.home() / "screencast"
    rows = list(prev)
    for v in voices:
        for sp in SPEEDS:
            name = v.replace(":", "-").replace(",", "+") + f"_{sp}"
            n = voice.Narrator({"name": v, "speed": sp}, "ide", sc / "models", sc / "cache" / "audition")
            w = n.wav(PARA); a, sr = sf.read(str(w))
            dst = out / f"{name}.wav"; dst.write_bytes(Path(w).read_bytes())
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", str(dst), "-c:a", "libmp3lame", "-q:a", "2", str(out / f"{name}.mp3")])
            words = len(PARA.split()); dur = len(a) / sr; ps = pauses(a.astype(np.float32))
            med, sd, sst = pitch(dst)
            rows.append(dict(voice=v, speed=sp, seconds=round(dur, 1), wpm=round(words / dur * 60), pauses=len(ps),
                             pause_mean=round(float(np.mean(ps)), 2) if ps else 0, pause_p90=round(float(np.percentile(ps, 90)), 2) if ps else 0,
                             f0_median=round(med) if med else None, f0_sd_hz=round(sd, 1) if sd else None, f0_sd_semitones=round(sst, 2) if sst else None,
                             lra=lra(dst), file=name))
            print(rows[-1], flush=True)
    (out / "results.json").write_text(json.dumps(rows, indent=1))
    hdr = "| voice | speed | seconds | words/min | pauses | mean pause s | p90 pause s | median F0 Hz | F0 sd (semitones) | LRA LU | listen |\n|---|---|---|---|---|---|---|---|---|---|---|\n"
    (out / "results.md").write_text(hdr + "".join(
        f"| {r['voice']} | {r['speed']} | {r['seconds']} | {r['wpm']} | {r['pauses']} | {r['pause_mean']} | {r['pause_p90']} | {r['f0_median']} | {r['f0_sd_semitones']} | {r['lra']} | [mp3]({r['file']}.mp3) |\n" for r in rows))

if __name__ == "__main__":
    main()
