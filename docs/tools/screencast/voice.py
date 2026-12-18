"""Narration synthesis with Kokoro (kokoro-onnx, full-precision model) and prosody engineering.

A narration line is split into sentences and long sentences into clauses.  Each piece is synthesized on its own, trimmed of
the model's own leading and trailing silence, faded at the edges, and joined with a pause set by the punctuation that ended
it (period 0.50 s, question 0.50 s, colon or semicolon 0.30 s, clause break 0.20 s, paragraph 0.80 s).  The line is then
passed once through a gentle de-esser, high-shelf cut and compressor (ffmpeg) and cached by the hash of everything that
shaped it: voice, speed, pauses, filter chain and the text the model saw.
"""
import hashlib, os, re, subprocess, tomllib
for _k in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "NUMEXPR_NUM_THREADS"):
    os.environ.setdefault(_k, "4")                       # the server is shared: no process may use all cores
import contextlib, fcntl, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SR = 24000

def load_toml(p):
    return tomllib.loads(Path(p).read_text()) if Path(p).exists() else {}

def sha(*parts):
    h = hashlib.sha256()
    for p in parts:
        h.update(str(p).encode()); h.update(b"\0")
    return h.hexdigest()

DEFAULT_PAUSES = {"period": 0.50, "question": 0.50, "colon": 0.30, "clause": 0.20, "paragraph": 0.80}
DEFAULT_FILTER = "highpass=f=70,deesser=i=0.3:m=0.5:f=0.5,treble=g=-1:f=7000,acompressor=threshold=-22dB:ratio=1.8:attack=15:release=220:makeup=1"

class Narrator:
    def __init__(self, vcfg, series, model_dir, cache_dir):
        self.spec = vcfg["name"]                      # "af_heart" or a blend "af_heart:0.6,bf_emma:0.4"
        self.speed = float(vcfg["speed"])
        self.pauses = {**DEFAULT_PAUSES, **vcfg.get("pauses", {})}
        self.filter = vcfg.get("filter", DEFAULT_FILTER)
        self.max_clause_words = int(vcfg.get("clause_words", 18))
        self.model_file = vcfg.get("model", "kokoro-v1.0.onnx")      # full precision (fp32); the fp16/int8 files are not used
        self.model_dir, self.cache = Path(model_dir), Path(cache_dir)
        self.cache.mkdir(parents=True, exist_ok=True)
        self.subs = load_toml(HERE / "pronounce.toml").get("words", {})
        self.subs.update(load_toml(HERE / series / "pronounce.toml").get("words", {}))
        self.rules = load_toml(HERE / "pronounce.toml").get("rules", []) + load_toml(HERE / series / "pronounce.toml").get("rules", [])
        self.phon = load_toml(HERE / "pronounce.toml").get("phonemes", {})
        self.phon.update(load_toml(HERE / series / "pronounce.toml").get("phonemes", {}))
        self._k = None
        self.synthesized = 0

    # ---------------------------------------------------------------- text for the ear
    def spoken(self, text):
        """The text as the model will see it: backticks dropped, [[rules]] (regex) applied, then the word table (longest
        key first), then snake_case and CamelCase identifiers split into words."""
        text = text.replace("`", "")
        for r in self.rules:
            text = re.sub(r["pattern"], r["replace"], text)
        for k in sorted(self.subs, key=len, reverse=True):
            text = re.sub(rf"(?<![\w]){re.escape(k)}(?![\w])" if k[0].isalnum() else rf"{re.escape(k)}", self.subs[k], text)
        text = re.sub(r"(?<=[A-Za-z])_(?=[A-Za-z])", " ", text)
        text = re.sub(r"(?<=[a-z])(?=[A-Z][a-z])", " ", text)
        return re.sub(r"[ \t]+", " ", text).strip()

    def pieces(self, text):
        """[(clause, pause_after_seconds)] for the spoken text; '//' in a line marks a paragraph break."""
        out = []
        for para in [p.strip() for p in text.split("//") if p.strip()]:
            sents = re.split(r"(?<=[.!?:;])\s+", para)
            for si, s in enumerate(sents):
                last = si == len(sents) - 1
                end = s.rstrip()[-1:]
                gap = {".": "period", "!": "period", "?": "question", ":": "colon", ";": "colon"}.get(end, "period")
                words = s.split()
                if len(words) > self.max_clause_words and "," in s:      # a long sentence: break at the comma nearest the middle
                    parts = [p for p in re.split(r"(?<=,)\s+", s) if p]
                    chunks, cur = [], ""
                    for p in parts:
                        cur = (cur + " " + p).strip()
                        if len(cur.split()) >= self.max_clause_words * 0.5:
                            chunks.append(cur); cur = ""
                    if cur: chunks.append(cur)
                    for ci, c in enumerate(chunks):
                        out.append((c, self.pauses["clause"] if ci < len(chunks) - 1 else self.pauses[gap]))
                else:
                    out.append((s, self.pauses[gap]))
            out[-1] = (out[-1][0], self.pauses["paragraph"])
        if out: out[-1] = (out[-1][0], 0.0)
        return out

    # ---------------------------------------------------------------- synthesis
    def key(self, text):
        return sha("kokoro2", self.model_file, self.spec, self.speed, sorted(self.pauses.items()), self.filter,
                   self.max_clause_words, self.spoken(text), sorted(self.phon.items()))[:24]

    def wav(self, text):
        p = self.cache / f"{self.key(text)}.wav"
        if not p.exists():
            self._synth(text, p)
        return p

    def _kokoro(self):
        if self._k is None:
            import onnxruntime as rt
            from kokoro_onnx import Kokoro
            so = rt.SessionOptions(); so.intra_op_num_threads = 4; so.inter_op_num_threads = 1
            sess = rt.InferenceSession(str(self.model_dir / self.model_file), sess_options=so, providers=["CPUExecutionProvider"])
            self._k = Kokoro.from_session(sess, str(self.model_dir / "voices-v1.0.bin"))
        return self._k

    def style(self):
        import numpy as np
        k = self._kokoro()
        if ":" not in self.spec and "," not in self.spec:
            return self.spec
        parts = [x.split(":") for x in self.spec.split(",")]
        ws = [float(w) for _, w in parts]; tot = sum(ws)
        return sum(k.get_voice_style(n) * (float(w) / tot) for n, w in parts)

    def _lang(self):
        """The espeak language of the phonemizer: en-gb only when every voice of the (blended) spec is British (bf_, bm_);
        American voices (af_, am_) always use en-us.  A wrong code here gives a strong accent."""
        names = [p.split(":")[0] for p in self.spec.split(",")]
        return "en-gb" if all(n[:2] in ("bf", "bm") for n in names) else "en-us"

    def _create(self, chunk, voice):
        """One chunk to samples.  `[word](/ipa/)` markup gives a phoneme hint: the text around it is phonemized by espeak and
        the hint is put in between (kokoro-onnx has no per-word phoneme markup of its own)."""
        k = self._kokoro()
        marks = list(re.finditer(r"\[([^\]]+)\]\(/([^/]+)/\)", chunk))
        plain = chunk
        for w, ipa in self.phon.items():                   # hints from pronounce.toml [phonemes]
            plain = re.sub(rf"(?<![\w]){re.escape(w)}(?![\w])", f"[{w}](/{ipa}/)", plain)
        marks = list(re.finditer(r"\[([^\]]+)\]\(/([^/]+)/\)", plain))
        if not marks:
            a, _ = k.create(plain, voice=voice, speed=self.speed, lang=self._lang())
            return a
        ph, pos = "", 0
        for m in marks:
            left = plain[pos:m.start()]
            if left.strip(): ph += k.tokenizer.phonemize(left, self._lang())
            ph += (" " if ph and not ph.endswith(" ") else "") + m.group(2) + " "
            pos = m.end()
        if plain[pos:].strip(): ph += k.tokenizer.phonemize(plain[pos:], self._lang())
        a, _ = k.create(ph.strip(), voice=voice, speed=self.speed, lang=self._lang(), is_phonemes=True)
        return a

    @staticmethod
    def trim(a, thresh_db=-46, keep=0.03):
        import numpy as np
        if len(a) == 0: return a
        env = np.abs(a); lim = 10 ** (thresh_db / 20)
        idx = np.where(env > lim)[0]
        if len(idx) == 0: return a
        s = max(0, idx[0] - int(keep * SR)); e = min(len(a), idx[-1] + int(keep * SR))
        return a[s:e]

    @staticmethod
    def fade(a, ms=8):
        import numpy as np
        n = min(int(SR * ms / 1000), len(a) // 2)
        if n > 0:
            ramp = np.linspace(0, 1, n, dtype=np.float32)
            a = a.copy(); a[:n] *= ramp; a[-n:] *= ramp[::-1]
        return a

    def render(self, text):
        """The raw (unfiltered) samples of a line."""
        import numpy as np
        voice = self.style()
        segs = []
        for chunk, gap in self.pieces(self.spoken(text)):
            a = self.fade(self.trim(self._create(chunk, voice)))
            segs += [a, np.zeros(int(SR * gap), dtype=np.float32)]
        return np.concatenate(segs) if segs else np.zeros(SR // 10, dtype=np.float32)

    @staticmethod
    @contextlib.contextmanager
    def tts_slot(n=4):
        """At most n syntheses run at once across all authors on this machine: take one of n lock files (shared dir), wait for a free one."""
        d = "/tmp/screencast-tts-locks"; os.makedirs(d, exist_ok=True)
        try: os.chmod(d, 0o777)
        except OSError: pass
        fds = [os.open(f"{d}/slot{i}", os.O_CREAT | os.O_RDWR, 0o666) for i in range(n)]
        got = None
        try:
            while got is None:
                for fd in fds:
                    try: fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB); got = fd; break
                    except OSError: pass
                if got is None: time.sleep(0.5)
            yield
        finally:
            if got is not None: fcntl.flock(got, fcntl.LOCK_UN)
            for fd in fds: os.close(fd)

    def _synth(self, text, out):
        import soundfile as sf
        with self.tts_slot(): audio = self.render(text)
        raw = str(out) + f".{os.getpid()}.raw.wav"
        sf.write(raw, audio, SR, subtype="PCM_16")
        if self.filter:
            r = subprocess.run(["nice", "-n", "10", "ffmpeg", "-y", "-loglevel", "error", "-threads", "4", "-i", raw, "-af", self.filter, "-ar", str(SR), "-c:a", "pcm_s16le", str(out) + f".{os.getpid()}.tmp.wav"],
                               capture_output=True, text=True)
            if r.returncode: raise RuntimeError("ffmpeg filter failed: " + r.stderr[-400:])
            os.replace(str(out) + f".{os.getpid()}.tmp.wav", out); os.remove(raw)
        else:
            os.replace(raw, out)
        self.synthesized += 1
        print(f"  tts: {Path(out).name} {len(audio) / SR:.1f}s  {text[:60]}", flush=True)
