#!/usr/bin/env python3
"""Script-based, updateable, narrated screencasts (runs on the build server dn1).

    cast.py <series> list
    cast.py <series> record  <NN|all> [--force] [--no-card]
    cast.py <series> synth   <NN|all>            # narration only (fills the audio cache, prints durations)
    cast.py <series> captions <NN|all>           # captions from the last recording's timeline
    cast.py <series> remix   <NN|all>            # new narration audio on the last raw capture (same timing)
    cast.py <series> dry     <NN>                # run the steps fast, no recording (finds broken targets)
    cast.py <series> probe                       # start the IDE, print its UI tree and save a screenshot
    cast.py <series> combine                     # one MP4 with chapter markers + combined captions

See README.md beside this file.  Everything is derived from: the chapter scripts, settings.toml, pronounce.toml, the
IDE build (hash of its binary).  Scratch lives in ~/screencast/work, the audio cache in ~/screencast/cache.
"""
import hashlib, json, os, re, shlex, shutil, signal, socket, subprocess, sys, time, tomllib, urllib.request
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOME = Path.home()
SC = Path(os.environ.get("SC_HOME", HOME / "screencast"))        # work, out and cache of this author
MODELS = Path(os.environ.get("SC_MODELS", HOME / "screencast" / "models"))
ENGINE_VERSION = "4"

# ------------------------------------------------------------------ settings

def load_toml(p):
    return tomllib.loads(Path(p).read_text()) if Path(p).exists() else {}

def settings(series):
    s = load_toml(HERE / "settings.toml")
    for k, v in load_toml(HERE / series / "series.toml").get("settings", {}).items():
        s.setdefault(k, {}).update(v) if isinstance(v, dict) else s.__setitem__(k, v)
    s["paths"] = {k: (os.path.expanduser(v) if v.startswith("~") else v) for k, v in s["paths"].items()}
    return s

def sh(cmd, **kw):
    return subprocess.run(cmd, shell=isinstance(cmd, str), text=True, capture_output=True, **kw)

def sha(*parts):
    h = hashlib.sha256()
    for p in parts:
        h.update(p if isinstance(p, bytes) else str(p).encode()); h.update(b"\0")
    return h.hexdigest()

def log(*a):
    print(*a, file=sys.stderr, flush=True)

# ------------------------------------------------------------------ chapter script

HEADERS = {"title", "goal", "project", "theme", "widgetset", "window", "setup", "settings", "env", "needs", "status", "covers", "summary", "mode", "before", "style"}
BLOCK_VERBS = {"slide"}                     # these keep their indented lines as separate lines (specs of slides)
VERBS = {"say", "sync", "pause", "type", "key", "click", "dblclick", "rightclick", "move", "drag", "menu", "scroll",
         "wait-window", "wait-ui", "wait-text", "wait-idle", "wait-file", "cmd", "caption", "highlight", "zoom", "fast",
         "mark", "shell", "pending", "snap", "callout", "lower", "keys", "slide", "split", "freeze", "feature", "next"}

@dataclass
class Step:
    verb: str
    args: str
    line: int

@dataclass
class Chapter:
    id: str
    name: str
    path: Path
    meta: dict = field(default_factory=dict)
    steps: list = field(default_factory=list)
    text: str = ""

    @property
    def title(self):
        return self.meta.get("title", self.name)

def parse_chapter(path):
    path = Path(path)
    text = path.read_text()
    m = re.match(r"(\d+)-(.+)\.cast$", path.name)
    ch = Chapter(m.group(1), m.group(2), path, text=text)
    last = None
    for n, raw in enumerate(text.splitlines(), 1):
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        if raw[0] in " \t" and last is not None:          # continuation of the previous line
            if isinstance(last, Step):
                last.args += ("\n" + raw.rstrip()) if last.verb in BLOCK_VERBS else " " + raw.strip()
            else:
                ch.meta[last] += " " + raw.strip()
            continue
        k, _, v = raw.partition(":")
        k, v = k.strip(), (v[1:] if k.strip() == "type" and v.startswith(" ") else v)       # `type:  x` keeps one leading space (`{space}` also works)
        v = v.rstrip() if k == "type" else v.strip()
        if k in HEADERS and not ch.steps:
            ch.meta[k] = (ch.meta[k] + "\n" + v) if k in ("setup", "settings", "env", "before") and k in ch.meta else v
            last = k
        elif k in VERBS:
            ch.steps.append(Step(k, v, n)); last = ch.steps[-1]
        else:
            sys.exit(f"{path}:{n}: unknown step or header '{k}'")
    return ch

IGNORED_SCRATCH = []

def chapters_of(series, which):
    """Chapter scripts by exact chapter number (`5` = `05`, never `50`..`59`).  Files with `scratch` in the name are authors' scratch casts:
    ignored unless `--scratch` is on the command line (the ignored ones are listed by `status`)."""
    files = sorted((HERE / series / "chapters").glob("*.cast"), key=lambda f: (int(f.name.split("-")[0]), f.name))
    if "--scratch" not in sys.argv:
        IGNORED_SCRATCH[:] = [f.name for f in files if "scratch" in f.name]
        files = [f for f in files if "scratch" not in f.name]
    if which not in ("all", None):
        want = {int(w) for w in which.split(",") if w.strip().isdigit()}
        files = [f for f in files if int(f.name.split("-")[0]) in want]
    return [parse_chapter(f) for f in files]

# ------------------------------------------------------------------ narration (Kokoro)

def Voice(cfg, series):
    """The series' narrator (voice.py): prosody-engineered Kokoro synthesis with a hash-keyed cache."""
    import voice as v
    return v.Narrator(cfg["voice"], series, MODELS, SC / "cache" / "tts")

def wav_len(p):
    import soundfile as sf
    i = sf.info(str(p)); return i.frames / i.samplerate

# ------------------------------------------------------------------ the display and the IDE

def tcp_port_busy(port):
    """True when something listens on (or has bound) the TCP port, on any address."""
    for host in ("127.0.0.1", "0.0.0.0"):
        with socket.socket() as s:
            try: s.bind((host, port))
            except OSError: return True
    return False

def display_busy(n):
    """Display :n is taken when its X socket or lock file exists, or a TCP port Xvnc may use is busy: the VNC port 5900+n and the X port 6000+n
    (displays from :110 collide with ssh X11 forwarding on 6010 and up)."""
    return any(Path(f).exists() for f in (f"/tmp/.X11-unix/X{n}", f"/tmp/.X{n}-lock")) or tcp_port_busy(5900 + n) or tcp_port_busy(6000 + n)

def free_display(start=None, tried=()):
    """A free display number in 100..199, searching from a random start so concurrent authors rarely race for the same one."""
    import random
    start = random.randint(100, 199) if start is None else start
    for k in range(100):
        n = 100 + (start - 100 + k) % 100
        if n not in tried and not display_busy(n): return n
    raise RuntimeError("no free X display in :100-:199")

def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0)); return s.getsockname()[1]

class Mcp:
    """Minimal MCP (streamable HTTP) client: used read-only (get_ui_tree, get_ide_state, screenshot) to find targets."""
    def __init__(self, port):
        self.url = f"http://127.0.0.1:{port}/mcp"; self.sid = None; self.n = 0

    def _post(self, body):
        h = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        if self.sid: h["Mcp-Session-Id"] = self.sid
        r = urllib.request.urlopen(urllib.request.Request(self.url, json.dumps(body).encode(), h), timeout=20)
        self.sid = r.headers.get("Mcp-Session-Id", self.sid)
        raw = r.read().decode()
        if raw.lstrip().startswith("event:") or "\ndata:" in raw or raw.startswith("data:"):
            raw = "".join(l[5:] for l in raw.splitlines() if l.startswith("data:"))
        return json.loads(raw) if raw.strip() else {}

    def init(self):
        self._post({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "screencast", "version": "1"}}})
        try: self._post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        except Exception: pass

    def call(self, tool, args=None):
        self.n += 1
        r = self._post({"jsonrpc": "2.0", "id": self.n, "method": "tools/call",
                        "params": {"name": tool, "arguments": args or {}}})
        if "error" in r: raise RuntimeError(r["error"])
        parts = r.get("result", {}).get("content", [])
        txt = "".join(p.get("text", "") for p in parts if p.get("type") == "text")
        try: return json.loads(txt)
        except Exception: return txt

class Session:
    """A private X display (Xvnc, 2x), openbox, the IDE with a private HOME, and the input helpers."""

    def __init__(self, cfg, ch, series, work, ide_bin):
        self.cfg, self.ch, self.series, self.work, self.ide_bin = cfg, ch, series, work, ide_bin
        d = cfg["display"]
        self.scale = d["scale"]
        self.lw, self.lh = d["width"], d["height"]                      # logical desktop
        self.pids = []
        self.mcp = None

    # -- processes
    def start_display(self):
        W, H = self.lw * self.scale, self.lh * self.scale
        tried = []
        for attempt in range(10):                                  # another author may take the number between our check and Xvnc's bind ("port already in use")
            n = free_display(tried=tried); tried.append(n)
            self.display = f":{n}"
            self.xvnc = subprocess.Popen(["Xvnc", self.display, "-geometry", f"{W}x{H}", "-depth", "24", "-SecurityTypes", "None",
                                          "-localhost", "-nolisten", "tcp"], stdout=open(self.work / "xvnc.log", "w"), stderr=subprocess.STDOUT)
            for _ in range(50):
                if Path(f"/tmp/.X11-unix/X{n}").exists() or self.xvnc.poll() is not None: break
                time.sleep(0.2)
            if self.xvnc.poll() is None: break
            log(f"Xvnc {self.display} did not start ({(self.work / 'xvnc.log').read_text()[-120:].strip()}); trying another display")
        else:
            raise RuntimeError("no free X display after 10 tries")
        self.env = dict(os.environ, DISPLAY=self.display)
        rc = self.work / "openbox-rc.xml"
        rc.write_text(OPENBOX_RC)
        self.ob = subprocess.Popen(["openbox", "--config-file", str(rc)], env=self.env, stdout=open(self.work / "openbox.log", "w"), stderr=subprocess.STDOUT)
        time.sleep(1)
        sh(f"xsetroot -solid '#20242a' -cursor_name left_ptr", env=self.env)
        self.pids = [("xvnc", self.xvnc.pid), ("openbox", self.ob.pid)]
        log(f"display {self.display} {W}x{H} xvnc={self.xvnc.pid} openbox={self.ob.pid}")

    def start_ide(self, project):
        # Neutral, private paths: nothing on screen may show the real user name or machine folders.
        neutral = Path("/tmp/ffcast"); neutral.mkdir(exist_ok=True)
        home = neutral / f"home-{self.series}-{self.ch.id}"
        if home.exists(): home.rename(neutral / f"old-{home.name}-{int(time.time())}")     # a fresh private HOME every run (nothing deleted)
        repo_real = Path(os.path.expanduser(self.cfg["paths"]["repo"])).resolve()
        ccl_real = Path(os.path.expanduser(self.cfg["paths"]["ccl_path"])).resolve()
        bound = False
        if os.environ.get("SC_NS") == "1" and not (neutral / "repo").is_symlink():
            # cargo prints the resolved path of a path dependency ("Compiling ccl (/home/<user>/...)"): inside the private namespace the
            # source tree is bind-mounted at /tmp/ffcast/repo, a real folder, so every path cargo resolves under it stays neutral
            (neutral / "repo").mkdir(exist_ok=True)
            if not (neutral / "repo" / "Cargo.toml").exists():      # not bound yet (a bind mount on the same disk is not seen by ismount)
                subprocess.run(["mount", "--bind", str(repo_real), str(neutral / "repo")], check=True)
            bound = True
            ccl_link = neutral / "ccl"
            if ccl_link.is_symlink(): ccl_link.unlink()
            ccl_link.symlink_to(neutral / "repo" / ccl_real.relative_to(repo_real) if ccl_real.is_relative_to(repo_real) else ccl_real)
        for name, real in (("ccl", self.cfg["paths"]["ccl_path"]), ("repo", self.cfg["paths"]["repo"]), ("cargo-target", str(SC / "cargo-target")), ("tmp", str(HOME / ".cache/rs-tmp"))):
            link = neutral / name
            if name in ("ccl", "repo") and bound: continue     # set up above (bind mount)
            if name in ("cargo-target", "tmp"): Path(real).mkdir(parents=True, exist_ok=True)       # the link's target must exist for cargo
            if link.is_symlink(): link.unlink()
            link.symlink_to(real)
        cfgd = home / ".config" / "final-forge"; cfgd.mkdir(parents=True, exist_ok=True)
        (home / ".bashrc").write_text("PS1='\\w $ '\n")                          # the terminal shows no user or host name
        proot = Path(self.cfg["paths"]["projects"]); proot.mkdir(parents=True, exist_ok=True)
        self.mcp_port = free_port()
        base = ["python_package=off", "analyzer_start=manual", "feature.setup.no_offer.rust=true",
                "feature.toolchain.prompted=rust-analyzer", "feature.notifications.toasts=off", f"feature.trust.folder.shots={proot}",
                ]
        extra = self.cfg.get("ide", {}).get("settings", []) + self.ch.meta.get("settings", "").split("\n")
        (cfgd / "assistant.txt").write_text(f"mcp_port={self.mcp_port}\nmcp_require_token=false\nmcp_auto_ui=true\n"
                                            "mcp_auto_destructive=true\nmcp_auto_external=true\nmcp_audit_log=false\n")
        (cfgd / "settings.txt").write_text("\n".join(base + [e for e in extra if e]) + "\n")
        theme = self.ch.meta.get("theme", self.cfg["ide"].get("theme", "light"))
        env = dict(self.env, HOME=str(home), XDG_CONFIG_HOME="", XDG_DATA_HOME="", XDG_CACHE_HOME="",
                   SHELL="/bin/bash", USER="user", LOGNAME="user", HOSTNAME="localhost", FINAL_FORGE_THEME=theme, FINAL_FORGE_NO_BROWSER="1", GDK_SCALE=str(self.scale), GDK_DPI_SCALE="1",
                   GDK_BACKEND="x11", NO_AT_BRIDGE="1", XCURSOR_SIZE=str(self.cfg["display"].get("cursor_size", 24) * self.scale), CARGO_HOME=str(HOME / ".cargo"), RUSTUP_HOME=str(HOME / ".rustup"),
                   PATH=f"{self.ide_bin / 'tools'}:{HOME / '.cargo/bin'}:{HOME / 'tools/sccache'}:" + os.environ["PATH"],
                   CARGO_TARGET_DIR=str(neutral / "cargo-target"), RUSTC_WRAPPER=str(HOME / "tools/sccache/sccache"),
                   CCL_PATH=str(neutral / "ccl"), TMPDIR=str(neutral / "tmp"))
        if (self.ide_bin / "tools/libccl.so").exists(): env["CRAW_CCL_LIB"] = str(self.ide_bin / "tools/libccl.so")
        craw_exe = self.ide_bin / "tools/craw"
        if craw_exe.exists():                                   # the IDE must use this build's craw for its language server, not an older craw-lsp from ~/.cargo/bin
            tools = neutral / "craw-tools"; tools.mkdir(exist_ok=True)
            for n in ("craw", "craw-lsp", "craw-dap", "crawler"):
                if not (tools / n).is_symlink(): (tools / n).symlink_to(craw_exe)
            env["CRAW_BIN_DIR"] = str(tools)
        for e in self.ch.meta.get("env", "").split("\n"):
            if "=" in e: k, _, v = e.partition("="); env[k.strip()] = v.strip()
        proj = project and str(Path(project))
        cmd = [str(self.ide_bin / "final-forge"), "--stdin-commands"] + ([proj] if proj else [])
        self.ide = subprocess.Popen(cmd, cwd=proj or str(proot), env=env, stdin=subprocess.PIPE, text=True,
                                    stdout=open(self.work / "ide.log", "w"), stderr=subprocess.STDOUT)
        self.pids.append(("ide", self.ide.pid))
        log(f"ide pid={self.ide.pid} mcp=:{self.mcp_port} project={proj}")
        self.mcp = Mcp(self.mcp_port)

    # How long a process may take to end after SIGTERM before it is killed: the IDE runs its exit sequence (layout, dev container stop:
    # it waits at most 5 s for `docker stop`); the display and the window manager end at once.
    STOP_GRACE = {"ide": 10.0}

    @staticmethod
    def gone_within(proc, pid, secs):
        """True when the process ended within `secs`: waits on its exit (a hung one is not waited for longer)."""
        try:
            if proc is not None and proc.pid == pid:
                proc.wait(timeout=secs); return True
            for _ in range(int(secs / 0.05)):                       # not our child: poll until it is gone
                os.kill(pid, 0); time.sleep(0.05)
        except subprocess.TimeoutExpired:
            return False
        except ProcessLookupError:
            return True
        return False

    def stop(self):
        procs = {"ide": getattr(self, "ide", None), "xvnc": getattr(self, "xvnc", None), "openbox": getattr(self, "ob", None)}
        for name, pid in reversed(self.pids):
            p, grace = procs.get(name), self.STOP_GRACE.get(name, 2.0)
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                continue
            if self.gone_within(p, pid, grace):
                continue
            log(f"{name} {pid} did not end {grace:g} s after SIGTERM: killed")
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            self.gone_within(p, pid, 5)
        # children of the IDE (the compiled program, cargo) die with their parent session
        sh(f"pkill -P {self.ide.pid}") if getattr(self, "ide", None) else None
        for name, pid in self.pids:
            log(f"stopped {name} {pid}")
        self.pids = []

    # -- IDE windows
    def ide_pids(self):
        out = [self.ide.pid] + [int(x) for x in sh(f"pgrep -P {self.ide.pid}").stdout.split()]
        return out

    def windows(self):
        """[(id, title, (x, y, w, h))] of the visible windows of the IDE process (physical pixels)."""
        res = []
        for p in self.ide_pids():
            for wid in sh(["xdotool", "search", "--onlyvisible", "--pid", str(p)], env=self.env).stdout.split():
                t = sh(["xdotool", "getwindowname", wid], env=self.env).stdout.strip()
                g = sh(["xdotool", "getwindowgeometry", "--shell", wid], env=self.env).stdout
                v = dict(l.split("=") for l in g.split() if "=" in l)
                if int(v.get("WIDTH", 1)) > 1 and int(v.get("HEIGHT", 1)) > 1:
                    res.append((wid, t, (int(v["X"]), int(v["Y"]), int(v["WIDTH"]), int(v["HEIGHT"]))))
        return res

    def main_window(self):
        ws = self.windows()
        return max(ws, key=lambda w: w[2][2] * w[2][3]) if ws else None

    def wait_window(self, title, timeout=30):
        t = time.time() + timeout
        while time.time() < t:
            for w in self.windows():
                if (w[1] == title[1:]) if title.startswith("=") else (title.lower() in w[1].lower()): return w
            time.sleep(0.3)
        raise TimeoutError(f"no window titled '{title}' (have: {[w[1] for w in self.windows()]})")

    def layout_main(self):
        w = self.wait_window("Final Forge", 90)
        S = self.scale
        sh(["xdotool", "windowmove", w[0], "0", "0"], env=self.env)
        # the frame (openbox Clearlooks: 2 px sides, 36 px title bar at 2x) is outside the client size
        sh(["xdotool", "windowsize", w[0], str(self.lw * S - 4), str(self.lh * S - 40)], env=self.env)
        time.sleep(0.5)
        sh(["xdotool", "windowmove", w[0], "0", "0"], env=self.env)

    # -- hidden driving (instant, not shown as input): stdin commands and MCP reads
    def cmd(self, line):
        self.ide.stdin.write(line + "\n"); self.ide.stdin.flush()
        time.sleep(0.4)

    def tree(self):
        if not self.mcp_ready:
            self.mcp.init(); self.mcp_ready = True
        return self.mcp.call("get_ui_tree", {})

    # -- input events (these are what the video shows)
    def xdo(self, *args):
        return sh(["xdotool", *map(str, args)], env=self.env)

    def mouse(self):
        out = dict(l.split("=") for l in self.xdo("getmouselocation", "--shell").stdout.split() if "=" in l)
        return int(out.get("X", 0)), int(out.get("Y", 0))

    def move_to(self, x, y, speed=1.0):
        """Glide the pointer to logical (x, y) with easing; ~60 steps per second, in one xdotool process."""
        S = self.scale; tx, ty = round(x * S), round(y * S)
        sx, sy = self.mouse()
        dist = ((tx - sx) ** 2 + (ty - sy) ** 2) ** 0.5 / S
        dur = min(1.1, 0.25 + dist / 1800) / speed
        n = max(2, int(dur * 60))
        chain = []
        for i in range(1, n + 1):
            t = i / n; e = t * t * (3 - 2 * t)
            chain += ["mousemove", round(sx + (tx - sx) * e), round(sy + (ty - sy) * e), "sleep", f"{dur / n:.4f}"]
        self.xdo(*chain)

    def click_at(self, x, y, button=1, count=1, dwell=0.18):
        self.move_to(x, y)
        time.sleep(dwell)
        args = ["click", "--repeat", count, "--delay", 90, button]
        self.xdo(*args)
        time.sleep(0.25)

    def type_text(self, text, mode="normal"):
        """Human-paced typing: word by word with a slightly uneven rhythm (reproducible: seeded by the text).  `@slow` and `@fast`
        change the pace; a long text (over 60 characters) is typed faster by itself."""
        import random
        rnd = random.Random(text)
        base = {"slow": 95, "normal": 62, "fast": 26}[mode]
        if mode == "normal" and len(text) > 60: base = 36
        for chunk in re.findall(r"\S+\s*|\s+", text):
            self.xdo("type", "--delay", int(base * rnd.uniform(0.75, 1.3)), "--clearmodifiers", "--", chunk)
            if mode != "fast": time.sleep(rnd.uniform(0.02, 0.10))

    def key(self, keys):
        for k in keys.split():
            self.xdo("key", "--clearmodifiers", k); time.sleep(0.12)

    def idle(self, still=0.7, timeout=30):
        """Wait until the screen has not changed for `still` seconds.  Frames are compared at 1/8 size in gray; a blinking
        caret or a clock changes only a few pixels, so differences under 0.15 of 255 (mean) count as still."""
        import numpy as np
        last, since, t_end = None, time.time(), time.time() + timeout
        while time.time() < t_end:
            cur = np.frombuffer(self.grab(vf="scale=iw/8:ih/8", out="raw"), dtype=np.uint8).astype(np.int16)
            if last is None or cur.shape != last.shape or np.abs(cur - last).mean() > 0.15:
                since = time.time()
            elif time.time() - since >= still:
                return True
            last = cur
            time.sleep(0.1)
        return False

    def grab(self, region=None, vf=None, out="png"):
        """One frame of the display as bytes (ffmpeg x11grab: unlike ImageMagick's `import` it does not grab the X server,
        which would close an open GTK menu).  region = (x, y, w, h) in physical pixels."""
        S = self.scale; x, y, w, h = region or (0, 0, self.lw * S, self.lh * S)
        cmd = ["ffmpeg", "-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-video_size", f"{w}x{h}", "-i", f"{self.display}.0+{x},{y}",
               "-frames:v", "1"] + (["-vf", vf] if vf else []) + (["-f", "image2pipe", "-c", "png", "-"] if out == "png" else ["-f", "rawvideo", "-pix_fmt", "gray", "-"])
        return subprocess.run(cmd, env=self.env, capture_output=True).stdout

    def save_png(self, path):
        Path(path).write_bytes(self.grab())

    # -- targets
    def ui_nodes(self):
        t = self.tree()
        out = []
        def walk(n):
            if isinstance(n, dict):
                if "bounds" in n and ("name" in n or "role" in n): out.append(n)
                for v in n.values(): walk(v)
            elif isinstance(n, list):
                for v in n: walk(v)
        walk(t)
        return out

    def find_ui(self, name, role=None, nth=1):
        nodes = self.ui_nodes()
        def ok(n, mode):
            nm = str(n.get("name", "")); r = str(n.get("role", ""))
            if role and role.lower() not in r.lower(): return False
            return nm == name if mode == 0 else name.lower() in nm.lower()
        for mode in (0, 1):
            hits = [n for n in nodes if ok(n, mode)]
            if len(hits) >= nth: return hits[nth - 1]
        return None

    def bounds_center(self, node):
        """Bounds of a UI-tree node are [left, top, right, bottom] in logical pixels of the desktop."""
        x1, y1, x2, y2 = node["bounds"]
        ox, oy = self.origin
        return ox + (x1 + x2) / 2, oy + (y1 + y2) / 2, (ox + x1, oy + y1, x2 - x1, y2 - y1)

    origin = (0, 0)
    mcp_ready = False

    def ocr_find(self, text, region=None, nth=1):
        """Logical (x, y, (x, y, w, h)) of the nth line/phrase on screen that contains `text` (tesseract on a crop of the
        capture).  region = (x, y, w, h) logical; None = the whole desktop."""
        S = self.scale
        x, y, w, h = region or (0, 0, self.lw, self.lh)
        png = self.grab((int(x * S), int(y * S), int(w * S) // 2 * 2, int(h * S) // 2 * 2))
        ocr = subprocess.run(["tesseract", "stdin", "stdout", "--psm", "11", "tsv"], input=png, capture_output=True).stdout.decode("utf8", "ignore")
        rows = [l.split("\t") for l in ocr.splitlines()[1:] if l.count("\t") >= 11]
        lines = {}
        for r in rows:
            if r[11].strip():
                lines.setdefault(tuple(r[2:5]), []).append(r)
        norm = lambda t: re.sub(r"\W+", "", t).lower()
        want, hits = norm(text), []
        for ws in lines.values():
            pos, spans = 0, []                                   # character span of each word in the joined line
            for r in ws:
                n = len(norm(r[11])); spans.append((pos, pos + n)); pos += n
            at = "".join(norm(r[11]) for r in ws).find(want)
            if at < 0: continue
            sel = [(r, c1, c2) for r, (c1, c2) in zip(ws, spans) if c2 > at and c1 < at + len(want)]
            def edge(r, c1, c2, k):                              # x of character k of a word (OCR may merge words)
                return int(r[6]) + int(r[8]) * (k - c1) / max(1, c2 - c1)
            x1 = edge(sel[0][0], sel[0][1], sel[0][2], max(at, sel[0][1]))
            x2 = edge(sel[-1][0], sel[-1][1], sel[-1][2], min(at + len(want), sel[-1][2]))
            y1 = min(int(r[7]) for r, _, _ in sel); y2 = max(int(r[7]) + int(r[9]) for r, _, _ in sel)
            hits.append((y1, x1, x2, y2))
        hits.sort()
        if len(hits) < nth: return None
        y1, x1, x2, y2 = hits[nth - 1]
        rx, ry, rw, rh = x + x1 / S, y + y1 / S, (x2 - x1) / S, (y2 - y1) / S
        return rx + rw / 2, ry + rh / 2, (rx, ry, rw, rh)

    def resolve(self, target):
        """Target text -> logical (x, y, rect or None).  Forms:
             450 300                  logical desktop coordinates
             ui "Caption" [role] [#n] a control of the IDE's UI tree (name, optional role, n-th match)
        """
        a = shlex.split(target)
        if len(a) >= 2 and all(re.fullmatch(r"-?\d+(\.\d+)?", x) for x in a[:2]):
            return float(a[0]), float(a[1]), None
        if a and a[0] == "ui":
            name = a[1]; role = None; nth = 1
            for x in a[2:]:
                if x.startswith("#"): nth = int(x[1:])
                else: role = x
            if not self.mcp_ready:
                self.mcp.init(); self.mcp_ready = True
            for _ in range(20):
                n = self.find_ui(name, role, nth)
                if n: break
                time.sleep(0.3)
            else:
                raise RuntimeError(f"no control '{name}' in the UI tree")
            x, y, r = self.bounds_center(n)
            return x, y, r
        if a and a[0] == "win":                  # win "Title" [dx dy]: the center of a window (or a point of it, logical px from its top left)
            w = self.wait_window(a[1], 10); gx, gy, gw, gh = [v / self.scale for v in w[2]]
            if len(a) >= 4: return gx + float(a[2]), gy + float(a[3]), (gx, gy, gw, gh)
            return gx + gw / 2, gy + gh / 2, (gx, gy, gw, gh)
        if a and a[0] == "text":                # text "Messages" [in X Y W H] [#n]  (OCR; for things the UI tree cannot name)
            name = a[1]; region = None; nth = 1; rest = a[2:]
            if rest[:1] == ["in"]: region = tuple(float(v) for v in rest[1:5]); rest = rest[5:]
            if rest[:1] and rest[0].startswith("#"): nth = int(rest[0][1:])
            for _ in range(6):
                r = self.ocr_find(name, region, nth)
                if r: return r
                time.sleep(0.5)
            raise RuntimeError(f"text '{name}' not found on screen")
        raise RuntimeError(f"bad target '{target}'")

MENUBAR = {"file": 19, "edit": 56, "view": 98, "search": 148, "refactor": 211, "run": 266, "debug": 315, "test": 364, "project": 414,
           "git": 461, "model": 505, "component": 578, "ai": 637, "tools": 675, "terminal": 733, "window": 801, "help": 855}

OPENBOX_RC = """<?xml version="1.0"?>
<openbox_config xmlns="http://openbox.org/3.4/rc">
<focus><focusNew>yes</focusNew><followMouse>no</followMouse></focus>
<placement><policy>Smart</policy><center>yes</center></placement>
<theme><name>Clearlooks</name><titleLayout>NLIMC</titleLayout><keepBorder>yes</keepBorder></theme>
<desktops><number>1</number></desktops>
<keyboard></keyboard><mouse><context name="Root"></context></mouse>
</openbox_config>
"""

# ------------------------------------------------------------------ the run of one chapter

class Run:
    """Walks the steps in real time.  Time zero is the first captured frame.  Narration is one track: a `say` starts when
    the previous one has ended; the actions after it run while it plays; `sync` waits for it to end.  The audio is
    placed afterwards at the recorded start times, so it cannot drift from the picture."""

    def __init__(self, ch, sess, voice, cfg, dry=False):
        self.ch, self.s, self.v, self.cfg, self.dry = ch, sess, voice, cfg, dry
        self.t0 = time.monotonic()
        self.clips, self.overlays, self.fast, self.marks, self.log_steps = [], [], [], [], []
        self.zooms, self.freezes, self.features = [], [], []
        self.speech_end = 0.0
        self.gap = cfg["pacing"]["speech_gap"]

    def now(self):
        return time.monotonic() - self.t0

    def sleep_until(self, t):
        d = t - self.now()
        if d > 0 and not self.dry: time.sleep(d)

    def pause(self, secs):
        time.sleep(secs * (0.7 if self.dry else 1))

    def run(self):
        self.pause(self.cfg["pacing"]["lead"])
        for st in self.ch.steps:
            try:
                self.log_steps.append(dict(t=round(self.now(), 2), line=st.line, verb=st.verb, args=st.args[:70]))
                getattr(self, "do_" + st.verb.replace("-", "_"))(st.args)
            except Exception as e:
                try: self.s.save_png(self.s.work / "fail.png")         # what the screen showed when the step failed
                except Exception: pass
                raise RuntimeError(f"{self.ch.path.name}:{st.line}: {st.verb}: {st.args[:60]} -> {e} (screen: work/{self.ch.id}/fail.png)") from e
        self.sleep_until(self.speech_end)
        self.pause(self.cfg["pacing"]["tail"])
        self.close_slide()
        return self.now()

    # narration
    def do_say(self, text):
        self.sleep_until(self.speech_end)
        w, d = say_wav(self.v, text, self.dry)
        start = self.now()
        self.clips.append(dict(t=start, dur=d, text=text, wav=str(w), spoken=self.v.spoken(text)))
        self.speech_end = start + d + self.gap
        if self.dry: self.speech_end = 0

    def do_sync(self, a):
        self.sleep_until(self.speech_end - self.gap + 0.1); self.close_slide()

    def close_slide(self):
        """End the slide that is waiting for a sync: it has shown until now."""
        ov = getattr(self, "open_slide", None)
        if ov: ov["dur"] = max(1.0, self.now() - ov["t"]); self.open_slide = None

    def do_pause(self, a):
        self.pause(float(a))

    # input
    def point(self, a):
        parts = shlex.split(a)
        btn = 1
        if parts and parts[-1] in ("left", "right", "middle"):
            btn = {"left": 1, "middle": 2, "right": 3}[parts.pop()]
        x, y, r = self.s.resolve(" ".join(shlex.quote(p) for p in parts))
        log(f"  target {a} -> {x:.1f},{y:.1f}")
        return x, y, btn

    def do_move(self, a):
        x, y, _ = self.point(a); self.s.move_to(x, y); self.pause(0.15)

    def do_click(self, a):
        x, y, b = self.point(a); self.s.click_at(x, y, b)

    def do_dblclick(self, a):
        x, y, b = self.point(a); self.s.click_at(x, y, b, 2)

    def do_rightclick(self, a):
        x, y, _ = self.point(a); self.s.click_at(x, y, 3)

    def do_drag(self, a):
        m = re.search(r"\s+with\s+((?:ctrl|shift|alt)(?:\+(?:ctrl|shift|alt))*)\s*$", a)           # drag: A -> B with ctrl | shift | alt (or ctrl+shift)
        mods = m.group(1).split("+") if m else []
        if m: a = a[:m.start()]
        s1, s2 = [p.strip() for p in a.split("->")]
        x1, y1, _ = self.point(s1); x2, y2, _ = self.point(s2)
        self.s.move_to(x1, y1); time.sleep(0.2)
        for k in mods: self.s.xdo("keydown", k)
        try:
            self.s.xdo("mousedown", 1); time.sleep(0.2)
            self.s.move_to(x2, y2, speed=0.8); time.sleep(0.2)
            self.s.xdo("mouseup", 1); time.sleep(0.3)
        finally:
            for k in reversed(mods): self.s.xdo("keyup", k)

    def do_scroll(self, a):
        n = int(a.split()[0]); self.s.xdo("click", "--repeat", abs(n), "--delay", 120, 5 if n > 0 else 4); self.pause(0.3)

    def do_menu(self, a):
        """menu: File > New Items... [=> "New Items"]
        Clicks the menu bar word, then each item (found by reading the popup with OCR).  With `=> title`, waits for a window
        with that title and, when it does not come (a click that a busy IDE ignored), closes the menu and tries again."""
        path, _, expect = a.partition("=>")
        expect = expect.strip().strip('"')
        for attempt in range(3):
            self.menu_once([p.strip() for p in path.split(">")])
            if not expect: return
            try:
                self.s.wait_window(expect, 8); self.pause(0.3); return
            except TimeoutError:
                log(f"  menu '{path.strip()}' did not open '{expect}' (attempt {attempt + 1}); closing the menu and retrying")
                self.s.save_png(f"{self.s.work}/menu-fail-{attempt}.png")
                self.s.key("Escape Escape")
                time.sleep(1)
        raise TimeoutError(f"menu '{path.strip()}' never opened '{expect}'")

    def menu_once(self, parts):
        S = self.s
        x, y = MENUBAR[parts[0].lower()], 21                 # measured at this font and 1600 px width (OCR is unreliable on a thin strip)
        r = (x - 10, y - 10, 20, 20)
        S.click_at(x, y); S.idle(0.5, 8); self.pause(1.0)
        left, top, width = max(0, r[0] - 10), 24, 420
        for depth, part in enumerate(parts[1:]):
            x, y, r = S.resolve(f'text {shlex.quote(part)} in {left} {top} {width} {S.lh - top}')
            last = part is parts[-1]
            px, py = S.mouse(); px, py = px / S.scale, py / S.scale
            # An L-shaped path: straight down out of the menu title first (a diagonal would cross the neighboring menu titles
            # and open their menus), straight across into a submenu first (a diagonal would cross the items in between).
            S.move_to(px, y) if depth == 0 else S.move_to(x, py)
            S.click_at(x, y, dwell=0.4) if last else S.move_to(x, y)
            if not last:
                S.idle(0.5, 8); self.pause(0.4); left, top = r[0] + 220, max(24, r[1] - 40)
        self.pause(0.35)

    def do_type(self, a):
        mode = "normal"
        m = re.search(r"\s@(slow|fast)\s*$", a)
        if m: mode = m.group(1); a = a[:m.start()]
        a = a.replace("{space}", " ")
        self.s.type_text(a, mode); self.pause(0.2)

    def do_key(self, a):
        if self.cfg.get("present", {}).get("auto_keys", False):
            for chord in a.split():
                self.overlays.append(dict(kind="keys", t=self.now(), dur=1.6, text=chord.replace("Return", "Enter").replace("Escape", "Esc")))
        self.s.key(a); self.pause(0.2)

    def do_cmd(self, a):
        self.s.cmd(a)

    def do_shell(self, a):
        r = sh(a, env=dict(self.s.env, PROJ=str(getattr(self.s, "project_dir", "") or ""), HERE=str(HERE)))
        if r.returncode: raise RuntimeError(r.stderr[-300:])

    def do_snap(self, a):
        """snap: name   saves the screen to work/<chapter>/name.png (an authoring aid; see `dry`)"""
        self.s.save_png(f"{self.s.work}/{a.strip()}.png")
        log(f"  snap {a.strip()}: windows {[(w[1], w[2]) for w in self.s.windows()]}")

    def do_pending(self, a):
        log(f"  pending step (skipped): {a}")

    # waits
    def do_wait_window(self, a):
        p = shlex.split(a); self.s.wait_window(p[0], float(p[1]) if len(p) > 1 else 30); self.pause(0.3)

    def do_wait_ui(self, a):
        p = shlex.split(a); name, to = p[0], float(p[1]) if len(p) > 1 else 30
        t = time.time() + to
        while time.time() < t:
            try:
                if self.s.find_ui(name): return
            except Exception: pass
            time.sleep(0.4)
        raise TimeoutError(f"control '{name}' did not appear")

    def do_wait_text(self, a):
        p = shlex.split(a); want, to = p[0], float(p[1]) if len(p) > 1 else 30
        t = time.time() + to
        while time.time() < t:
            ocr = subprocess.run(["tesseract", "stdin", "stdout", "--psm", "11"], input=self.s.grab(), capture_output=True).stdout.decode("utf8", "ignore")
            if want.lower() in ocr.lower(): return
            time.sleep(1)
        raise TimeoutError(f"text '{want}' not seen")

    def do_wait_idle(self, a):
        p = a.split(); self.s.idle(float(p[0]) if p else 0.7, float(p[1]) if len(p) > 1 else 30)

    def do_wait_file(self, a):
        p = shlex.split(a); path, to = os.path.expandvars(p[0]), float(p[1]) if len(p) > 1 else 60
        t = time.time() + to
        while time.time() < t:
            if Path(path).exists(): return
            time.sleep(0.5)
        raise TimeoutError(f"{path} did not appear")

    # ------------------------------------------------------------------ presentation: events on the timeline, rendered afterwards
    @staticmethod
    def split_for(a, default):
        m = re.search(r"\s+for\s+([\d.]+)\s*s?\s*$", a)
        return (a[:m.start()].strip(), float(m.group(1))) if m else (a.strip(), default)

    def rect_of(self, head):
        """Logical rect (x, y, w, h) of a ui/win/text target, or of four numbers; two numbers are a point."""
        p = shlex.split(head)
        if p and p[0] in ("ui", "win", "text"):
            return list(self.s.resolve(head)[2])
        nums = [float(x) for x in p[:4]]
        return nums if len(nums) == 4 else [nums[0], nums[1], 1.0, 1.0]

    def hold(self, secs):
        """Block the action track for a presentation that replaces the picture (slide, split, freeze)."""
        self.pause(secs)

    def do_caption(self, a):
        m = re.match(r'\s*("(?:[^"]*)"|\S+)\s*(?:for\s+)?([\d.]+)?\s*$', a)
        text = shlex.split(m.group(1))[0] if m else a
        self.overlays.append(dict(kind="caption", t=self.now(), dur=float(m.group(2)) if m and m.group(2) else 3.0, text=text))

    def do_highlight(self, a):
        head, dur = self.split_for(a, 2.5)
        if re.fullmatch(r"[\d.\s-]+", head) and len(head.split()) == 5:       # legacy: x y w h seconds
            *nums, dur = [float(x) for x in head.split()]; rect = nums
        else:
            rect = self.rect_of(head)
        self.overlays.append(dict(kind="highlight", t=self.now(), dur=dur, rect=rect))

    def do_callout(self, a):
        """callout: [N] "label" @ <target> [for secs]     N makes a numbered badge"""
        body, dur = self.split_for(a, 3.0)
        left, _, tgt = body.rpartition(" @ ")
        toks = shlex.split(left)
        badge = int(toks[0]) if len(toks) > 1 and toks[0].isdigit() else None
        text = toks[-1]
        self.overlays.append(dict(kind="callout", t=self.now(), dur=dur, text=text, badge=badge, rect=self.rect_of(tgt)))

    def do_lower(self, a):
        """lower: "Feature name" ["Shortcut or note"] [for secs]"""
        body, dur = self.split_for(a, 4.0)
        toks = shlex.split(body)
        self.overlays.append(dict(kind="lower", t=self.now(), dur=dur, text=toks[0], sub=toks[1] if len(toks) > 1 else ""))

    def do_keys(self, a):
        body, dur = self.split_for(a, 1.8)
        self.overlays.append(dict(kind="keys", t=self.now(), dur=dur, text=shlex.split(body)[0]))

    def do_zoom(self, a):
        """zoom: <target|x y w h> [for secs]   eases in and holds;   zoom: out   eases back to the full picture."""
        if a.strip() == "out":
            self.zooms.append(dict(t=self.now(), out=True)); return
        head, dur = self.split_for(a, None)
        if dur is None and re.fullmatch(r"[\d.\s-]+", head) and len(head.split()) == 5:    # legacy: x y w h seconds
            *nums, dur = [float(x) for x in head.split()]; rect = nums
        else:
            rect = self.rect_of(head)
        self.zooms.append(dict(t=self.now(), rect=rect, dur=dur))

    def do_slide(self, a):
        """slide: <title|bullets|compare|diagram|code> [for secs]  + indented spec lines (see README)"""
        import present
        spec = present.parse_slide(a); self.close_slide()
        ov = dict(kind="slide", t=self.now(), dur=spec["dur"] or 1.0, spec=spec); self.overlays.append(ov)
        if spec["dur"] and spec["until"] != "sync": self.hold(spec["dur"])          # `for N`: the slide lasts N seconds
        else: self.open_slide = ov                                                    # default / `until: sync`: until the next sync: or slide:

    def do_next(self, a):
        raise RuntimeError("next: is only for slide-only chapters (mode: slides)")

    def do_split(self, a):
        """split: <regionA> | <regionB> ["label A" "label B"] [at -secs] [for secs]    two live regions side by side;
        `at -3` takes the left one from 3 s earlier (a before and after)."""
        body, dur = self.split_for(a, 5.0)
        at = 0.0
        m = re.search(r"\s+at\s+(-?[\d.]+)\s*$", body)
        if m: at = float(m.group(1)); body = body[:m.start()]
        labels = re.findall(r'"([^"]*)"', body); body = re.sub(r'"[^"]*"', "", body).strip()
        left, _, right = body.partition("|")
        self.overlays.append(dict(kind="split", t=self.now(), dur=dur, a=self.rect_of(left), b=self.rect_of(right), at=at, labels=labels))
        self.hold(dur)

    def do_freeze(self, a):
        """freeze: secs   holds the current picture for that long while the narration goes on"""
        d = float(a.split()[0]); self.freezes.append(dict(t=self.now(), dur=d)); self.hold(d)

    def do_mark(self, a):
        self.marks.append(dict(t=self.now(), text=a))

    def do_feature(self, a):
        """feature: id [id ...]   tags the moment a feature from features.toml is SHOWN running or in use (a typed snippet with its result
        visible, a UI interaction). Put it right after the step that makes the result visible. A spoken mention is not a demonstration."""
        self.features.append(dict(t=self.now(), ids=shlex.split(a.replace(",", " "))))

    def do_fast(self, a):
        """fast: 8   starts a stretch played 8x faster (a build, a wait);   fast: off   ends it."""
        if a.strip() == "off":
            if self.fast and "b" not in self.fast[-1]: self.fast[-1]["b"] = self.now()
        else:
            self.sleep_until(self.speech_end)                 # no speech may run into a sped-up stretch
            self.fast.append(dict(a=self.now(), f=float(a)))


# ------------------------------------------------------------------ video
import present

def plan_segments(tl):
    """Cut the raw capture [0, duration] into segments: normal, fast (speed factor), zoom (an eased zoom into a region) and
    freeze (one held frame).  Returns [dict(a, b, f, kind, ...)]; a freeze occupies raw time that is not shown."""
    D = tl["duration"]
    fast = [(f["a"], min(f.get("b", D), D), f["f"]) for f in tl.get("fast", [])]
    frz = [(z["t"], min(z["t"] + z["dur"], D), z["t"]) for z in tl.get("freezes", [])]
    zooms, cur = [], None
    for z in sorted(tl.get("zooms", []), key=lambda z: z["t"]):
        if cur and (z.get("out") or True):
            zooms.append((cur["t"], z["t"], cur["rect"])); cur = None
        if not z.get("out"):
            cur = z
            if z.get("dur"):
                zooms.append((z["t"], min(z["t"] + z["dur"], D), z["rect"])); cur = None
    if cur: zooms.append((cur["t"], D, cur["rect"]))
    cuts = sorted({0.0, D} | {x for a, b, _ in fast + frz + zooms for x in (a, b) if 0 <= x <= D})
    segs = []
    for p, q in zip(cuts, cuts[1:]):
        if q - p < 1e-3: continue
        m = (p + q) / 2; seg = dict(a=p, b=q, f=1.0, kind="normal")
        for a, b, A in frz:
            if a <= m < b: seg.update(kind="freeze", at=A)
        if seg["kind"] == "normal":
            for a, b, f in fast:
                if a <= m < b: seg.update(f=f, kind="fast")
        if seg["kind"] == "normal":
            for a, b, r in zooms:
                if a <= m < b: seg.update(kind="zoom", rect=r, za=a, zb=b)
        if segs and segs[-1]["kind"] == seg["kind"] and segs[-1]["f"] == seg["f"] and segs[-1].get("at") == seg.get("at") \
                and segs[-1].get("za") == seg.get("za") and segs[-1].get("zb") == seg.get("zb"):
            segs[-1]["b"] = q
        else:
            segs.append(seg)
    return segs

def out_time(t, segs):
    o = 0.0
    for s in segs:
        if t <= s["a"]: return o
        if t < s["b"]: return o + (t - s["a"]) / s["f"]
        o += (s["b"] - s["a"]) / s["f"]
    return o

def zoom_filter(seg, W, H, S, fps):
    """zoompan with an eased in and out: z and the window center are functions of the output frame number."""
    x, y, w, h = [v * S for v in seg["rect"]]
    cx, cy = x + w / 2, y + h / 2
    Z = max(1.12, min(W / max(w * 1.45, 1), H / max(h * 1.45, 1), 2.6))
    dz = (seg["b"] - seg["a"]); ti = to = min(0.7, dz / 2.2)
    p = f"clip(min((on/{fps})/{ti:.3f},({dz:.3f}-on/{fps})/{to:.3f}),0,1)"
    e = f"(({p})*({p})*(3-2*({p})))"
    z = f"(1+({Z:.3f}-1)*{e})"
    px = f"(iw/2+({cx:.1f}-iw/2)*{e})"; py = f"(ih/2+({cy:.1f}-ih/2)*{e})"
    return (f"zoompan=z='{z}':x='max(0,min({px}-iw/zoom/2,iw-iw/zoom))':y='max(0,min({py}-ih/zoom/2,ih-ih/zoom))':d=1:s={W}x{H}:fps={fps}")

def png_window(inputs, fc, n_in, png, a, b, fps, fin=0.2, fout=0.2, crop=True, tag="o"):
    """Add a PNG as an input that exists only from a to b (seconds in the timeline it is overlaid on): its own fades, and its
    transparent margin cropped away (so it is cheap).  Returns (label, x, y, next input index)."""
    from PIL import Image
    x = y = 0
    if crop:
        im = Image.open(png); bb = im.getchannel("A").getbbox() if im.mode == "RGBA" else None
        if bb: x, y = bb[0], bb[1]; cp = Path(str(png) + ".crop.png"); im.crop(bb).save(cp); png = cp
    d = max(0.05, b - a)
    inputs += ["-loop", "1", "-framerate", str(fps), "-t", f"{d + 0.05:.3f}", "-i", str(png)]
    fc.append(f"[{n_in}:v]format=rgba,fade=in:st=0:d={fin:.2f}:alpha=1,fade=out:st={max(0.0, d - fout):.3f}:d={fout:.2f}:alpha=1,setpts=PTS+{a:.3f}/TB[{tag}{n_in}]")
    return f"{tag}{n_in}", x, y, n_in + 1

def build_chapter_video(tl, raw, out, cfg, work, series, ch, title_card):
    S = cfg["display"]["scale"]; W, H = cfg["display"]["width"] * S, cfg["display"]["height"] * S
    OW, OH = cfg["output"]["width"], cfg["output"]["height"]; fps = cfg["capture"]["fps"]
    bg = cfg.get("present", {}).get("slide_background", "gradient")
    segs = plan_segments(tl)
    otot = out_time(tl["duration"], segs)
    inputs = ["-i", str(raw)]; fc = []; n_in = 1
    anchored = [o for o in tl["overlays"] if o["kind"] in ("highlight", "callout")]
    fixed = [o for o in tl["overlays"] if o["kind"] in ("caption", "lower", "keys", "slide", "split")]
    n_split = sum(1 for o in fixed if o["kind"] == "split")
    # 1. the raw picture, with the overlays that belong to the screen (they zoom with it)
    src = "0:v"
    if n_split:
        fc.append(f"[0:v]split={1 + 2 * n_split}[rawmain]" + "".join(f"[rp{i}]" for i in range(2 * n_split))); src = "rawmain"
    cur = src
    for k, ov in enumerate(anchored):
        png = work / f"an{k}.png"; present.overlay_png(ov, W, H, S, png)
        a, b = ov["t"], min(tl["duration"], ov["t"] + ov["dur"])
        lab, x, y, n_in = png_window(inputs, fc, n_in, png, a, b, fps, tag="ap")
        fc.append(f"[{cur}][{lab}]overlay={x}:{y}:eof_action=pass[ao{k}]"); cur = f"ao{k}"
    # 2. segments: speed, zoom, freeze
    labels = []
    fc.append(f"[{cur}]fps={fps}[basefps]")
    if len(segs) > 1: fc.append(f"[basefps]split={len(segs)}" + "".join(f"[bs{i}]" for i in range(len(segs))))
    for i, sg in enumerate(segs):
        inp = f"bs{i}" if len(segs) > 1 else "basefps"
        if sg["kind"] == "freeze":
            n = sg["b"] - sg["a"]
            fc.append(f"[{inp}]trim=start={sg['at']:.3f}:end={sg['at'] + 0.1:.3f},setpts=PTS-STARTPTS,select=eq(n\\,0),tpad=stop_mode=clone:stop_duration={n:.3f},setpts=PTS-STARTPTS[s{i}]")
        else:
            f = f"[{inp}]trim={sg['a']:.3f}:{sg['b']:.3f},setpts=(PTS-STARTPTS)/{sg['f']:.3f}"
            if sg["kind"] == "zoom": f += "," + zoom_filter(sg, W, H, S, fps)
            fc.append(f + f"[s{i}]")
        labels.append(f"[s{i}]")
    fc.append("".join(labels) + f"concat=n={len(segs)}:v=1:a=0[base]")
    cur = "base"
    # 3. fixed overlays in output time: captions, lower thirds, keycaps, slides, splits
    k_sp = 0
    for k, ov in enumerate(fixed):
        a = out_time(ov["t"], segs); b = min(otot, a + ov["dur"])
        if ov["kind"] == "slide":
            spec = ov["spec"]; nst = present.slide_states(spec)
            step = (b - a - 0.5) / max(1, nst) if nst > 1 else 0
            for st in range(nst):
                png = slide_image(spec, cfg, W, H, S, st, bg)
                sa = a if st == 0 else a + 0.3 + st * step
                lab, x, y, n_in = png_window(inputs, fc, n_in, png, sa, b, fps, fin=0.4 if st == 0 else 0.3, fout=0.3, crop=False, tag="sp")
                fc.append(f"[{cur}][{lab}]overlay=0:0:eof_action=pass[so{k}_{st}]"); cur = f"so{k}_{st}"
        elif ov["kind"] == "split":
            bgp = work / f"split{k}.png"; pw, ph = int(W * 0.45), int(H * 0.5)
            im = present.background(W, H, S, bg)
            from PIL import ImageDraw
            d = ImageDraw.Draw(im)
            for pi, lab in enumerate((ov["labels"] + ["", ""])[:2]):
                x0 = int(W * 0.04 + pi * W * 0.48)
                d.rounded_rectangle([x0 - 6 * S, int(H * 0.2) - 6 * S, x0 + pw + 6 * S, int(H * 0.2) + ph + 6 * S], radius=10 * S, outline=present.PAL["line"], width=2 * S)
                if lab: d.text((x0, int(H * 0.2) - 44 * S), lab, font=present.font(24 * S, True), fill=present.PAL["accent"] if pi == 0 else present.PAL["green"])
            im.save(bgp)
            blab, _, _, n_in = png_window(inputs, fc, n_in, bgp, a, b, fps, fin=0.3, fout=0.3, crop=False, tag="spb")
            outs = []
            for pi, (rect, off) in enumerate(((ov["a"], ov["at"]), (ov["b"], 0.0))):
                rx, ry, rw, rh = [v * S for v in rect]; sc = min(pw / rw, ph / rh)
                tt = ov["t"] + off
                x0 = int(W * 0.04 + pi * W * 0.48)
                fc.append(f"[rp{k_sp * 2 + pi}]fps={fps},trim={tt:.3f}:{tt + ov['dur']:.3f},setpts=PTS-STARTPTS+{a:.3f}/TB,crop={int(rw)}:{int(rh)}:{int(rx)}:{int(ry)},scale={int(rw * sc) // 2 * 2}:{int(rh * sc) // 2 * 2}:flags=lanczos[spp{k}_{pi}]")
                outs.append((f"spp{k}_{pi}", x0, int(H * 0.2) + (ph - int(rh * sc)) // 2))
            fc.append(f"[{blab}][{outs[0][0]}]overlay={outs[0][1]}:{outs[0][2]}:eof_action=pass[spt{k}]")
            fc.append(f"[spt{k}][{outs[1][0]}]overlay={outs[1][1]}:{outs[1][2]}:eof_action=pass[spu{k}]")
            fc.append(f"[{cur}][spu{k}]overlay=0:0:eof_action=pass[sx{k}]"); cur = f"sx{k}"; k_sp += 1
        else:
            png = work / f"fx{k}.png"; present.overlay_png(ov, W, H, S, png)
            lab, x, y, n_in = png_window(inputs, fc, n_in, png, a, b, fps, tag="fp")
            fc.append(f"[{cur}][{lab}]overlay={x}:{y}:eof_action=pass[fo{k}]"); cur = f"fo{k}"
    fc.append(f"[{cur}]scale={OW}:{OH}:flags=lanczos,fps={cfg['output']['fps']},format=yuv420p[vout]")
    # 4. audio: the narration clips at their (re-mapped) start times
    for c in tl["clips"]: inputs += ["-i", c["wav"]]
    if tl["clips"]:
        for j, c in enumerate(tl["clips"]):
            ms = int(out_time(c["t"], segs) * 1000)
            fc.append(f"[{n_in + j}:a]aresample=48000,adelay={ms}|{ms}[a{j}]")
        fc.append("".join(f"[a{j}]" for j in range(len(tl["clips"]))) +
                  f"amix=inputs={len(tl['clips'])}:normalize=0:dropout_transition=0,loudnorm=I={cfg['audio']['lufs']}:TP=-1.5:LRA=9,pan=stereo|c0=c0|c1=c0,apad[aout]")
    else:
        fc.append("anullsrc=r=48000:cl=stereo[aout]")
    flt = work / "filter.txt"; flt.write_text(";\n".join(fc))
    cmd = ["nice", "-n", "10", "ffmpeg", "-y", "-loglevel", "error", "-threads", "4", "-filter_threads", "4", *inputs, "-filter_complex_script", str(flt), "-map", "[vout]", "-map", "[aout]",
           "-t", f"{otot + 0.05:.2f}", "-c:v", "libx264", "-preset", cfg["output"]["preset"], "-crf", str(cfg["output"]["crf"]),
           "-profile:v", "high", "-movflags", "+faststart", "-c:a", "aac", "-b:a", "160k", "-ar", "48000", str(out)]
    r = sh(cmd)
    if r.returncode: sys.exit("ffmpeg failed:\n" + r.stderr[-1800:])
    return otot

def fmt_t(t, comma):
    ms = int(round(t * 1000)); h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return f"{h:02d}:{m:02d}:{s:02d}{',' if comma else '.'}{ms:03d}"

def cues(tl, segs, offset=0.0):
    """One cue per sentence (long ones are split at 84 characters); a clip's time is shared by characters."""
    out = []
    for c in tl["clips"]:
        sents = [s for s in re.split(r"(?<=[.!?])\s+|\s//\s", c["text"].strip()) if s]
        pieces = []
        for s in sents:
            while len(s) > 84:
                cut = s.rfind(" ", 0, 84); cut = cut if cut > 30 else 84
                pieces.append(s[:cut]); s = s[cut:].strip()
            pieces.append(s)
        tot = sum(len(p) for p in pieces); t = out_time(c["t"], segs) + offset
        for p in pieces:
            d = c["dur"] * len(p) / tot
            out.append((t, t + d - 0.05, p)); t += d
    return out

def write_captions(tl, base, offset=0.0):
    segs = plan_segments(tl)
    cs = cues(tl, segs, offset)
    Path(f"{base}.vtt").write_text("WEBVTT\n\n" + "".join(f"{fmt_t(a, 0)} --> {fmt_t(b, 0)}\n{t}\n\n" for a, b, t in cs))
    Path(f"{base}.srt").write_text("".join(f"{i}\n{fmt_t(a, 1)} --> {fmt_t(b, 1)}\n{t}\n\n" for i, (a, b, t) in enumerate(cs, 1)))
    return cs

# ------------------------------------------------------------------ capture

def start_capture(sess, raw, cfg, work):
    S = cfg["display"]["scale"]; W, H = cfg["display"]["width"] * S, cfg["display"]["height"] * S
    prog = work / "ffprogress.txt"
    if prog.exists(): prog.unlink()
    cmd = ["ffmpeg", "-y", "-loglevel", "error", "-progress", str(prog), "-stats_period", "0.05",
           "-f", "x11grab", "-framerate", str(cfg["capture"]["fps"]), "-video_size", f"{W}x{H}", "-draw_mouse", "1",
           "-i", f"{sess.display}.0+0,0", "-fps_mode", "cfr", "-c:v", "libx264", "-preset", "ultrafast", "-crf", str(cfg["capture"]["crf"]),
           "-pix_fmt", "yuv444p", "-threads", "4", str(raw)]
    p = subprocess.Popen(cmd, env=sess.env, stderr=open(work / "capture.log", "w"), stdin=subprocess.DEVNULL)
    t_end = time.time() + 20
    while time.time() < t_end:
        if prog.exists() and re.search(r"frame=[1-9]", prog.read_text()): return p, time.monotonic()
        time.sleep(0.02)
    raise RuntimeError("capture did not start: " + (work / "capture.log").read_text()[-300:])

def stop_capture(p):
    p.send_signal(signal.SIGINT)
    try: p.wait(30)
    except subprocess.TimeoutExpired: p.kill()

# ------------------------------------------------------------------ driver

def ide_bin_of(cfg):
    p = Path(os.environ.get("SC_IDE_BIN") or os.path.expandvars(cfg["paths"]["ide_bin"])).expanduser()
    if not (p / "final-forge").exists(): sys.exit(f"no IDE build in {p} (see README: Build the IDE)")
    return p

def build_id(cfg):
    p = ide_bin_of(cfg) / "final-forge"
    return sha(p.stat().st_size, hashlib.sha256(p.read_bytes()).hexdigest())[:16]

def prepare_project(cfg, ch):
    """The chapter's sample as a fresh copy under the neutral project folder; returns the folder or None."""
    proj = ch.meta.get("project", "none")
    if proj in ("none", ""): return None
    src = Path(os.path.expandvars(cfg["paths"]["repo"])) / proj
    if not src.exists(): src = HERE / proj
    dst = Path(cfg["paths"]["projects"]) / Path(proj).name
    if dst.exists(): shutil.move(str(dst), str(SC / "work" / f"old-{dst.name}-{int(time.time())}"))
    dst.mkdir(parents=True)
    for item in src.iterdir():
        if item.name in ("target", ".git"): continue
        (shutil.copytree if item.is_dir() else shutil.copy)(item, dst / item.name)
    ct = dst / "Cargo.toml"
    if ct.exists():
        ct.write_text(ct.read_text().replace('path = "../../', 'path = "/tmp/ffcast/repo/'))
    return dst

# ------------------------------------------------------------------ real craw output for slides, and slide-only chapters
def craw_bin(cfg):
    return Path(os.environ.get("CRAW") or os.path.expanduser(cfg.get("craw", {}).get("bin", "~/code/targets/Craw-fix3/debug/craw")))

_BUILD = {}
def craw_build_id(cfg):
    b = craw_bin(cfg)
    if str(b) not in _BUILD:
        if not b.exists(): raise RuntimeError(f"no craw build at {b} (set [craw] bin in settings.toml or CRAW)")
        st = b.stat(); _BUILD[str(b)] = sha(st.st_size, st.st_mtime_ns)[:12]
    return _BUILD[str(b)]

def extract_rust(text):
    """The user code of `craw transpile` output: everything before the location tables, without craw_at() bookkeeping and source comments."""
    keep = []
    for ln in text.split("\n"):
        if ln.startswith("pub static CRAW_FILES") or ln.startswith("pub fn craw_start"): break
        ln = re.sub(r"craw_at\(\d+\);\s*", "", ln); ln = re.sub(r"//\s*craw:.*$", "", ln).rstrip()
        if ln.strip(): keep.append(ln)
    return keep

def wrap_code(lines, width=78):
    out = []
    for ln in lines:
        ind = len(ln) - len(ln.lstrip())
        while len(ln) > width:
            cut = max(ln.rfind(", ", ind + 8, width), ln.rfind("(", ind + 8, width), ln.rfind(" ", ind + 8, width))
            if cut <= ind + 8: cut = width
            out.append(ln[:cut + 1].rstrip()); ln = " " * (ind + 8) + ln[cut + 1:].lstrip()
        out.append(ln)
    return out

def craw_exec(code, via, cfg, extra_files=None):
    """Run a snippet with the real craw: via interp (craw repl), compiled (craw run) or transpile.  Cached by (snippet, via, craw build)."""
    key = sha("craw-exec", code, via, craw_build_id(cfg), json.dumps(extra_files or {}, sort_keys=True))[:24]
    cf = SC / "cache" / "craw" / f"{key}.json"
    if cf.exists(): return json.loads(cf.read_text())
    import tempfile
    d = Path(tempfile.mkdtemp(prefix="slide-"))
    (d / "main.craw").write_text(code + "\n")
    for n, t in (extra_files or {}).items(): (d / n).parent.mkdir(parents=True, exist_ok=True); (d / n).write_text(t)
    craw = str(craw_bin(cfg))
    env = dict(os.environ, PATH=f"{HOME / '.cargo/bin'}:{HOME / 'tools/sccache'}:" + os.environ["PATH"], CRAW_UI_WIDGETSET="nogui", RUSTC_WRAPPER=str(HOME / "tools/sccache/sccache"))
    # craw prints its cache folder in some messages: a neutral link to the real cache keeps the user's home off the slides
    neutral_cache = Path("/tmp/craw-cache")
    if not neutral_cache.exists(): (HOME / ".cache/craw").mkdir(parents=True, exist_ok=True); neutral_cache.symlink_to(HOME / ".cache/craw")
    env["CRAW_CACHE"] = str(neutral_cache)
    ccl = SC.parent / "screencast" / "bin/tools/libccl.so"
    if ccl.exists(): env["CRAW_CCL_LIB"] = str(ccl)
    if via == "shell":                                 # a shell snippet (CLI features): `craw` on the PATH is the configured build
        link = SC / "craw-bin"; link.mkdir(parents=True, exist_ok=True)
        if (link / "craw").is_symlink() or (link / "craw").exists(): (link / "craw").unlink()
        (link / "craw").symlink_to(craw_bin(cfg)); env["PATH"] = f"{link}:" + env["PATH"]
    cmd = {"interp": [craw, "repl", "main.craw"], "compiled": [craw, "run", "main.craw"], "transpile": [craw, "transpile", "main.craw"], "shell": ["bash", "-c", code]}[via]
    try:
        r = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=300, env=env)
        res = dict(rc=r.returncode, out=r.stdout, err=r.stderr)
    except subprocess.TimeoutExpired:
        res = dict(rc=124, out="", err="timeout after 300 s")
    if via == "transpile" and (d / "main.rs").exists(): res["rust"] = (d / "main.rs").read_text()
    cf.parent.mkdir(parents=True, exist_ok=True); cf.write_text(json.dumps(res))
    return res

def split_files(lines):
    """A `#!file name` line starts another file of the snippet (module recipes): returns (main text, {name: text}); main is everything before the first marker."""
    main, files, cur = [], {}, None
    for l in lines:
        m = re.match(r"#!file\s+(\S+)\s*$", l.strip())
        if m: cur = files.setdefault(m.group(1), []); continue
        (main if cur is None else cur).append(l)
    return "\n".join(main), {n: "\n".join(t) for n, t in files.items()}

def snippet_failed(code, res):
    return RuntimeError("slide snippet failed (rc=%s):\n%s\n--- output ---\n%s%s" % (res["rc"], code, res["out"], res["err"]))

def eval_expr(prelude, expr, cfg):
    res = craw_exec("\n".join(prelude + [f"print({expr})"]), "interp", cfg)
    if res["rc"] != 0 or "error:" in res["err"].lower(): raise snippet_failed("\n".join(prelude + [f"print({expr})"]), res)
    return (res["out"].strip().split("\n") or [""])[0]

def resolve_slide(spec, cfg):
    """Fill the parts of a slide that must never be typed by hand: code from a file, the output of a run, the Rust of a transpile, the
    cells marked `@`.  Mutates and returns spec."""
    if spec.get("_resolved"): return spec
    if spec["kind"] == "image":
        p = Path(os.path.expanduser(spec["file"]))
        if not p.is_absolute(): p = HERE / spec["file"]
        if not p.exists(): raise RuntimeError(f"slide image not found: {spec['file']}")
        spec["imghash"] = hashlib.sha256(p.read_bytes()).hexdigest()[:12]; spec["file"] = str(p)
        spec["_resolved"] = True; return spec
    if spec["file"]:
        p = Path(os.path.expanduser(spec["file"]))
        if not p.exists() and str(spec["file"]).startswith("/mnt/c/Code/Craw/"):
            rel = spec["file"][len("/mnt/c/Code/Craw/"):]
            p = next((q for q in (SC / "craw-src" / rel, HOME / "code/Craw" / rel) if q.exists()), p)
        if not p.exists(): raise RuntimeError(f"slide file not found: {spec['file']}")
        ls = p.read_text().split("\n")
        if spec["lines"]:
            nums = parse_lines(spec["lines"]); ls = [ls[i - 1] for i in nums if i <= len(ls)]
        spec["code"] = ls
    code = "\n".join(spec["code"])
    if spec["kind"] == "code" and spec["run"]:
        main_code, files = split_files(spec["code"])
        res = craw_exec(main_code, spec["via"] if spec["via"] in ("interp", "compiled", "shell") else "interp", cfg, files)
        text = (res["out"] + res["err"]).rstrip("\n")
        if spec["expect"]:
            m = re.match(r'error\s*"?(.*?)"?$', spec["expect"]); want = m.group(1) if m else spec["expect"]
            if res["rc"] == 0 and "error" not in text.lower(): raise RuntimeError(f"slide expected an error but the snippet ran cleanly:\n{code}\n{text}")
            if want and want.lower() not in text.lower(): raise RuntimeError(f"slide expected error text {want!r}, got:\n{text}\nsnippet:\n{code}")
        elif res["rc"] != 0 or (spec["via"] != "shell" and "error:" in res["err"].lower()): raise snippet_failed(code, res)   # shell: only the exit status decides (`cmd || true` shows an error on purpose)
        spec["output"] = text.split("\n") if text else ["(no output)"]
    if spec["kind"] == "code" and spec["code2"] and spec["run2"] == "rust":      # the second language is compiled and run for real; both must print the same
        script = "cat > main.rs <<'RUST_EOF'\n" + "\n".join(spec["code2"]) + "\nRUST_EOF\nrustc -O -o prog main.rs 2>&1 && ./prog"
        r2 = craw_exec(script, "shell", cfg)
        got = (r2["out"] + r2["err"]).rstrip("\n")
        if r2["rc"] != 0: raise snippet_failed("\n".join(spec["code2"]), r2)
        if got.strip() != "\n".join(spec["output"]).strip(): raise RuntimeError(f"the Rust version prints something else than the Craw version:\nRust: {got}\nCraw: {chr(10).join(spec['output'])}")
    if spec["kind"] == "rust":
        res = craw_exec(code, "transpile", cfg)
        if res["rc"] != 0 or "rust" not in res: raise snippet_failed(code, res)
        spec["rust"] = wrap_code(extract_rust(res["rust"]))
    if spec["kind"] in ("table", "steps"):
        pre = list(spec["code"])
        if spec["kind"] == "table":
            ex = next((i for i, c in enumerate(spec["cols"]) if c.lower() in ("example", "expression", "code")), 2)
            for r in spec["rows"]:
                for i, c in enumerate(r):
                    if c == "@": r[i] = eval_expr(pre, r[ex], cfg)
        else:
            for s in spec["steps"]:
                if len(s) > 2 and s[2] == "@": s[2] = eval_expr(pre, s[0], cfg)
    spec["_resolved"] = True
    return spec

def parse_lines(v):
    import present
    return present.parse_range(v)

def PRESENT_HASH():
    return hashlib.sha256((HERE / "present.py").read_bytes()).hexdigest()[:10]

def slide_image(spec, cfg, W, H, S, state, bg):
    """PNG path of one state of a slide, cached by content (the resolved spec, so a Craw change that changes an output makes a new picture)."""
    import copy
    spec = resolve_slide(spec, cfg)
    body = {k: v for k, v in spec.items() if not k.startswith("_")}
    png = SC / "cache" / "slides" / (sha("slide4", PRESENT_HASH(), json.dumps(body, sort_keys=True), W, H, S, state, bg)[:20] + ".png")
    if not png.exists():
        png.parent.mkdir(parents=True, exist_ok=True)
        try: present.slide_png(spec, W, H, S, state, png, bg)
        except ValueError as e: raise RuntimeError(f"slide '{spec.get('title') or spec['kind']}': {e}")
    return png

# ---- slide-only chapters: no display, no IDE, no capture
SLIDE_VERBS = {"say", "sync", "pause", "slide", "next", "feature", "mark"}

def is_slides_chapter(ch):
    return ch.meta.get("mode", "").strip() == "slides" or (not ch.meta.get("project") or ch.meta.get("project") == "none") and ch.steps and all(s.verb in SLIDE_VERBS for s in ch.steps) and any(s.verb == "slide" for s in ch.steps)

class SlideRun:
    """A virtual clock: narration drives time (a `say` lasts as long as its audio plus a gap); a `slide` stays until the next slide;
    `next:` reveals the slide's next stage at the current time."""
    def __init__(self, ch, voice, cfg):
        self.ch, self.v, self.cfg = ch, voice, cfg
        self.t = cfg["pacing"].get("lead_slides", 0.8); self.gap = cfg["pacing"].get("slide_gap", 0.35)
        self.clips, self.overlays, self.features, self.marks, self.steps = [], [], [], [], []
        self.cur = None; self.hold_until = 0.0

    def close(self):
        if self.cur:
            self.cur["dur"] = max(self.t, self.hold_until) - self.cur["t"]; self.t = max(self.t, self.hold_until); self.cur = None

    def run(self):
        import present
        for st in self.ch.steps:
            self.steps.append(dict(t=round(self.t, 2), line=st.line, verb=st.verb, args=st.args[:70]))
            try: getattr(self, "do_" + st.verb)(st.args)
            except Exception as e: raise RuntimeError(f"{self.ch.path.name}:{st.line}: {st.verb}: {st.args[:60]} -> {e}") from e
        self.t += self.cfg["pacing"].get("tail_slides", 1.2); self.close()
        return self.t

    def do_say(self, text):
        w, d = say_wav(self.v, text, getattr(self, "dry", False))
        self.clips.append(dict(t=self.t, dur=d, text=text, wav=str(w), spoken=self.v.spoken(text))); self.t += d + self.gap

    def do_sync(self, a): pass
    def do_pause(self, a): self.t += float(a)
    def do_mark(self, a): self.marks.append(dict(t=self.t, text=a))
    def do_feature(self, a): self.features.append(dict(t=self.t, ids=shlex.split(a.replace(",", " "))))

    def do_slide(self, a):
        import present
        self.close(); spec = present.parse_slide(a)
        self.cur = dict(kind="slide", t=self.t, dur=0.0, spec=spec, stages=[], mode="slides")
        self.hold_until = self.t + (spec["dur"] or 0)
        self.overlays.append(self.cur)

    def do_next(self, a):
        if not self.cur: raise RuntimeError("next: needs a slide before it")
        self.cur["stages"].append(self.t)

def render_slides(tl, cfg, work, out):
    """Straight from slide pictures and narration to MP4: stills joined by cross-fades, no capture."""
    import present
    OW, OH, fps = cfg["output"]["width"], cfg["output"]["height"], cfg["output"]["fps"]
    S = OW / 1600; W, H = OW, OH
    bg = cfg.get("present", {}).get("slide_background", "gradient")
    D = tl["duration"]; XD = 0.35
    # state intervals: (start time, png)
    ivs = []
    for ov in sorted(tl["overlays"], key=lambda o: o["t"]):
        spec = resolve_slide(ov["spec"], cfg); n = present.slide_states(spec); t0, t1 = ov["t"], ov["t"] + ov["dur"]
        ts = [t0] + list(ov["stages"])
        if not ov["stages"] and n > 1:                      # no next: steps: spread the reveals over the first two thirds of the slide
            ts = [t0 + (t1 - t0) * 0.66 * i / n for i in range(n)]
        elif len(ov["stages"]) < n - 1:
            raise RuntimeError(f"a '{spec['kind']}' slide has {n} states but {len(ov['stages'])} next: steps")
        for s in range(n): ivs.append((ts[s] if s < len(ts) else ts[-1], slide_image(spec, cfg, W, H, S, s, bg), t1))
    # gaps before the first slide / between slides are covered by the neighbors; start at 0
    if not ivs: raise RuntimeError("a slide-only chapter needs at least one slide")
    ivs.sort(key=lambda x: x[0]); ivs[0] = (0.0, ivs[0][1], ivs[0][2])
    starts = [i[0] for i in ivs] + [D]
    inputs, fc = [], []
    for i, (t0, png, _) in enumerate(ivs):
        dur = starts[i + 1] - t0 + (XD if i < len(ivs) - 1 else 0.5)
        inputs += ["-loop", "1", "-framerate", "10", "-t", f"{dur:.3f}", "-i", str(png)]
        fc.append(f"[{i}:v]fps={fps},format=yuv420p[c{i}]")
    cur = "c0"
    for i in range(1, len(ivs)):
        fc.append(f"[{cur}][c{i}]xfade=transition=fade:duration={XD}:offset={starts[i]:.3f}[x{i}]"); cur = f"x{i}"
    fc.append(f"[{cur}]trim=0:{D:.3f},setpts=PTS-STARTPTS,format=yuv420p[vout]")
    n0 = len(ivs)
    for c in tl["clips"]: inputs += ["-i", c["wav"]]
    if tl["clips"]:
        for j, c in enumerate(tl["clips"]):
            ms = int(c["t"] * 1000); fc.append(f"[{n0 + j}:a]aresample=48000,adelay={ms}|{ms}[a{j}]")
        fc.append("".join(f"[a{j}]" for j in range(len(tl["clips"]))) + f"amix=inputs={len(tl['clips'])}:normalize=0:dropout_transition=0,loudnorm=I={cfg['audio']['lufs']}:TP=-1.5:LRA=9,pan=stereo|c0=c0|c1=c0,apad[aout]")
    else: fc.append("anullsrc=r=48000:cl=stereo[aout]")
    flt = work / "filter.txt"; flt.write_text(";\n".join(fc))
    cmd = ["nice", "-n", "10", "ffmpeg", "-y", "-loglevel", "error", "-threads", "4", "-filter_threads", "4", *inputs, "-filter_complex_script", str(flt), "-map", "[vout]", "-map", "[aout]", "-t", f"{D:.2f}",
           "-c:v", "libx264", "-preset", cfg["output"]["preset"], "-crf", str(cfg["output"]["crf"]), "-profile:v", "high", "-movflags", "+faststart",
           "-c:a", "aac", "-b:a", "160k", "-ar", "48000", str(out)]
    r = sh(cmd)
    if r.returncode: sys.exit("ffmpeg failed:\n" + r.stderr[-1800:])

def say_wav(voice, text, dry):
    """(wav path, seconds).  A dry run never synthesizes: a cached line gives its exact length, a new one an estimate (about 2.6 words a second)."""
    if dry:
        p = voice.cache / f"{voice.key(text)}.wav"
        return (p, wav_len(p)) if p.exists() else ("", len(text.split()) / 2.6)
    w = voice.wav(text); return w, wav_len(w)

def dry_slides(series, ch, cfg, voice):
    run = SlideRun(ch, voice, cfg); run.dry = True; dur = run.run()
    import present
    for ov in run.overlays:
        resolve_slide(ov["spec"], cfg)
        n = present.slide_states(ov["spec"])
        if ov["stages"] and len(ov["stages"]) != n - 1: log(f"  warning: a '{ov['spec']['kind']}' slide has {n} states but {len(ov['stages'])} next: steps")
    log(f"slide-only dry run ok: {len(run.clips)} narration lines, {len(run.overlays)} slides, {dur:.0f} s; every snippet ran")
    return "dry"

def slides_hash(series, ch, cfg, voice, legacy=False):
    uses_craw = any(s.verb == "slide" and re.search(r"^\s*(run|file|via)\s*:|row:.*@|step:.*@|^\s*rust\b|^slide: rust", s.args, re.M) for s in ch.steps)
    try: cb = craw_build_id(cfg) if uses_craw else ""
    except RuntimeError: cb = "none"
    return sha(chapter_hash(series, ch, cfg, voice, "slides", legacy), cb)

def record_slides(series, ch, cfg, voice, force=False, card=True, bid=None):
    work = SC / "work" / series / ch.id; work.mkdir(parents=True, exist_ok=True)
    outd = SC / "out" / series; outd.mkdir(parents=True, exist_ok=True)
    stem = f"{ch.id}-{ch.name}"
    h = slides_hash(series, ch, cfg, voice)
    hf = outd / f"{stem}.hash"
    if not force and hash_current(hf, series, ch, cfg, voice, "slides") and (outd / f"{stem}.mp4").exists():
        log(f"chapter {ch.id} unchanged (script + craw build), reusing {stem}.mp4"); hf.write_text(h); return "reused"
    for st in ch.steps:
        if st.verb == "say": voice.wav(st.args)
    t0 = time.time()
    run = SlideRun(ch, voice, cfg); dur = run.run()
    tl = dict(chapter=ch.id, name=ch.name, title=ch.title, duration=dur, clips=run.clips, overlays=run.overlays, fast=[], marks=run.marks, steps=run.steps, zooms=[], freezes=[], features=run.features, mode="slides")
    body = work / "body.mp4"
    render_slides(tl, cfg, work, body)
    (work / "timeline.json").write_text(json.dumps(tl, indent=1, default=str))
    assemble_cards(series, ch, cfg, tl, body, work, outd, card)
    hf.write_text(h)
    log(f"slide-only render took {time.time() - t0:.0f} s")
    return "recorded"


def record(series, ch, cfg, voice, force=False, dry=False, card=True, bid=None):
    if is_slides_chapter(ch):
        if dry: return dry_slides(series, ch, cfg, voice)
        return record_slides(series, ch, cfg, voice, force, card, bid)
    work = SC / "work" / series / ch.id; work.mkdir(parents=True, exist_ok=True)
    outd = SC / "out" / series; outd.mkdir(parents=True, exist_ok=True)
    stem = f"{ch.id}-{ch.name}"
    h = chapter_hash(series, ch, cfg, voice, bid)
    hf = outd / f"{stem}.hash"
    if not force and not dry and hash_current(hf, series, ch, cfg, voice, bid) and (outd / f"{stem}.mp4").exists():
        log(f"chapter {ch.id} unchanged (script + build), reusing {stem}.mp4"); hf.write_text(h); return "reused"
    if not dry:
        for st in ch.steps:                                          # synthesize first: the durations are needed (a dry run only estimates them)
            if st.verb == "say": voice.wav(st.args)
    proj = prepare_project(cfg, ch)
    for line in ch.meta.get("before", "").split("\n"):                # `before:` commands: run on this host before the IDE starts and before capture (not in the video)
        if line.strip():
            r = sh(line.strip(), cwd=str(proj or cfg["paths"]["projects"]), env=dict(os.environ, PROJ=str(proj or ""), HERE=str(HERE)))
            if r.returncode: raise RuntimeError(f"before: '{line.strip()[:60]}' failed: {r.stderr[-300:]}")
    sess = Session(cfg, ch, series, work, ide_bin_of(cfg))
    sess.project_dir = proj
    cap = None
    try:
        sess.start_display(); sess.start_ide(proj)
        sess.layout_main()
        time.sleep(cfg["pacing"]["settle"])
        w = sess.main_window()
        # dismiss start-up prompts (small windows titled "Final Forge")
        for wid, t, g in sess.windows():
            if g[2] < 700 * sess.scale: sess.xdo("key", "--window", wid, "Escape"); time.sleep(0.8)
        for line in ch.meta.get("setup", "").split("\n"):
            if line.strip(): sess.cmd(line.strip())
        sess.idle(0.8, 20)
        sess.move_to(sess.lw * 0.55, sess.lh * 0.5, 3)
        raw = work / "raw.mkv"
        if not dry:
            cap, t0 = start_capture(sess, raw, cfg, work)
        run = Run(ch, sess, voice, cfg, dry)
        run.t0 = time.monotonic() if dry else t0
        dur = run.run()
        if cap: stop_capture(cap); cap = None
    finally:
        if cap: stop_capture(cap)
        sess.stop()
    if dry:
        log(f"dry run ok: {len(run.clips)} narration lines, {dur:.1f}s of actions"); return "dry"
    tl = dict(chapter=ch.id, name=ch.name, title=ch.title, duration=dur, clips=run.clips, overlays=run.overlays,
              fast=run.fast, marks=run.marks, steps=run.log_steps, zooms=run.zooms, freezes=run.freezes, features=run.features)
    (work / "timeline.json").write_text(json.dumps(tl, indent=1))
    assemble(series, ch, cfg, tl, raw, work, outd, card)
    hf.write_text(h)
    return "recorded"

CARD_S, END_S = 3.0, 2.5

def plan_of(series):
    return load_toml(HERE / series / "plan.toml").get("chapter", [])

def still_clip(png, secs, out, cfg, fade=0.4):
    r = sh(["nice", "-n", "10", "ffmpeg", "-y", "-loglevel", "error", "-threads", "4", "-loop", "1", "-framerate", str(cfg["output"]["fps"]), "-t", str(secs), "-i", str(png),
            "-f", "lavfi", "-t", str(secs), "-i", "anullsrc=r=48000:cl=stereo", "-vf", f"fade=in:d={fade},fade=out:st={secs - fade}:d={fade},format=yuv420p",
            "-c:v", "libx264", "-preset", cfg["output"]["preset"], "-crf", str(cfg["output"]["crf"]), "-c:a", "aac", "-b:a", "160k", "-shortest", str(out)])
    if r.returncode: sys.exit(r.stderr[-800:])

def assemble(series, ch, cfg, tl, raw, work, outd, card=True):
    body = work / "body.mp4"
    build_chapter_video(tl, raw, body, cfg, work, series, ch, card)
    assemble_cards(series, ch, cfg, tl, body, work, outd, card)

def assemble_cards(series, ch, cfg, tl, body, work, outd, card=True):
    OW, OH = cfg["output"]["width"], cfg["output"]["height"]
    stem = f"{ch.id}-{ch.name}"
    stc = load_toml(HERE / series / "series.toml")
    final = outd / f"{stem}.mp4"
    off = 0.0
    if card:
        plan = plan_of(series); total = len(plan) or int(ch.id)
        nxt = next((p["title"] for p in plan if int(p["id"]) == int(ch.id) + 1), "")
        bg = cfg.get("present", {}).get("slide_background", "gradient")
        present.card_png(OW, OH, 1, stc.get("title", series), ch.title, ch.meta.get("goal", ""), "", work / "card.png", int(ch.id), total, bg)
        present.end_card_png(OW, OH, 1, stc.get("title", series), nxt, int(ch.id), total, work / "end.png", bg)
        still_clip(work / "card.png", CARD_S, work / "card.mp4", cfg); still_clip(work / "end.png", END_S, work / "end.mp4", cfg)
        lst = work / "concat.txt"; lst.write_text(f"file '{work / 'card.mp4'}'\nfile '{body}'\nfile '{work / 'end.mp4'}'\n")
        r = sh(["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", str(lst), "-c", "copy", "-movflags", "+faststart", str(final)])
        if r.returncode: sys.exit(r.stderr[-800:])
        off = CARD_S
    else:
        shutil.copy(body, final)
    tl["card_s"] = off
    (work / "timeline.json").write_text(json.dumps(tl, indent=1, default=str))
    write_captions(tl, outd / stem, off)
    info = sh(["ffprobe", "-v", "error", "-show_entries", "format=duration:stream=width,height", "-of", "csv=p=0", str(final)]).stdout.split()
    log(f"chapter {ch.id}: {final.name} {final.stat().st_size / 1e6:.1f} MB  {info}")
    shutil.copy(work / "timeline.json", outd / f"{stem}.timeline.json")

def combine(series, cfg, chs):
    outd = SC / "out" / series; work = SC / "work" / series; work.mkdir(parents=True, exist_ok=True)
    stc = load_toml(HERE / series / "series.toml")
    OW, OH = cfg["output"]["width"], cfg["output"]["height"]
    have = [c for c in chs if (outd / f"{c.id}-{c.name}.mp4").exists() and c.id != "00"]      # 00 is the toolbox example, not part of the series
    if not have: sys.exit("no chapters recorded")
    tcard = work / "series-card.mp4"; cp = work / "series-card.png"
    present.card_png(OW, OH, 1, "Final Forge" if series == "ide" else "Craw", stc.get("title", series), stc.get("subtitle", ""), stc.get("blurb", ""), cp)
    still_clip(cp, 4, tcard, cfg, 0.5)
    files = [tcard] + [outd / f"{c.id}-{c.name}.mp4" for c in have]
    durs = [float(sh(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(f)]).stdout) for f in files]
    meta = [";FFMETADATA1", f"title={stc.get('title', series)}"]
    t = 0.0
    vtt, srt, n = ["WEBVTT\n"], [], 0
    for i, f in enumerate(files):
        if i > 0:
            c = have[i - 1]
            meta += ["[CHAPTER]", "TIMEBASE=1/1000", f"START={int(t * 1000)}", f"END={int((t + durs[i]) * 1000)}", f"title={int(c.id)}. {c.title}"]
            tl = json.loads((outd / f"{c.id}-{c.name}.timeline.json").read_text())
            for a, b, txt in cues(tl, plan_segments(tl), t + tl.get('card_s', CARD_S)):
                n += 1; vtt.append(f"{fmt_t(a, 0)} --> {fmt_t(b, 0)}\n{txt}\n"); srt.append(f"{n}\n{fmt_t(a, 1)} --> {fmt_t(b, 1)}\n{txt}\n")
        t += durs[i]
    mf = work / "chapters.ffmeta"; mf.write_text("\n".join(meta) + "\n")
    lst = work / "all.txt"; lst.write_text("".join(f"file '{f}'\n" for f in files))
    out = outd / f"{series}-all.mp4"
    r = sh(["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", str(lst), "-i", str(mf), "-map_metadata", "1", "-map_chapters", "1",
            "-c", "copy", "-movflags", "+faststart", str(out)])
    if r.returncode: sys.exit(r.stderr[-800:])
    (outd / f"{series}-all.vtt").write_text("\n".join(vtt)); (outd / f"{series}-all.srt").write_text("\n".join(srt))
    log(f"combined: {out.name} {out.stat().st_size / 1e6:.1f} MB, {t:.0f}s, {len(have)} chapters")

def remix(series, ch, cfg, voice):
    work = SC / "work" / series / ch.id; outd = SC / "out" / series
    tl = json.loads((work / "timeline.json").read_text()); raw = work / "raw.mkv"
    lines = [s.args for s in ch.steps if s.verb == "say"]
    if len(lines) != len(tl["clips"]): sys.exit("narration lines were added or removed: record again")
    for c, text in zip(tl["clips"], lines):
        c["text"] = text; w = voice.wav(text); c["wav"] = str(w); c["dur"] = wav_len(w)
    for a, b in zip(tl["clips"], tl["clips"][1:]):
        if a["t"] + a["dur"] > b["t"]: log(f"  warning: line at {a['t']:.1f}s now runs into the next one; record again")
    (work / "timeline.json").write_text(json.dumps(tl, indent=1))
    assemble(series, ch, cfg, tl, raw, work, outd)

def captions_only(series, ch, cfg):
    work = SC / "work" / series / ch.id; outd = SC / "out" / series
    tl = json.loads((work / "timeline.json").read_text())
    lines = [s.args for s in ch.steps if s.verb == "say"]
    if len(lines) == len(tl["clips"]):
        for c, t in zip(tl["clips"], lines): c["text"] = t
    write_captions(tl, outd / f"{ch.id}-{ch.name}", tl.get('card_s', CARD_S))

def probe(series, cfg):
    ch = Chapter("00", "probe", Path("probe.cast"), meta={"project": "none"})
    work = SC / "work" / series / "probe"; work.mkdir(parents=True, exist_ok=True)
    sess = Session(cfg, ch, series, work, ide_bin_of(cfg))
    try:
        sess.start_display(); sess.start_ide(None); sess.layout_main(); time.sleep(6)
        print("windows:", sess.windows())
        for n in sess.ui_nodes():
            if n.get("name"): print(f'{n.get("role","")[:12]:12} {n["name"][:50]!r:54} {n["bounds"]}')
        sess.save_png(f"{work}/probe.png")
        for i, t in enumerate(os.environ.get("PROBE_CLICK", "").split("|")):      # PROBE_CLICK='Events|Problems' tests targets
            if t:
                x, y, _ = sess.resolve(t if t[0].isdigit() else f"ui {shlex.quote(t)}"); log(f"click {t} at {x},{y}"); sess.click_at(x, y); time.sleep(1.5)
                sess.save_png(f"{work}/probe-click{i}.png")
        log(f"screenshot {work}/probe.png")
    finally:
        sess.stop()

# ------------------------------------------------------------------ authoring support: lint, plan, status, verify-coverage
def exit_on_failures(failed):
    """One failing chapter must not stop the others: the summary comes at the end and the exit status is non-zero."""
    if not failed: return
    print(f"\n{len(failed)} chapter(s) FAILED, the others were processed:")
    for cid, msg in failed.items(): print(f"  {cid}: " + msg.replace("\n", "\n      ")[:1500])
    sys.exit(1)

def lint_module():
    import importlib.util
    spec = importlib.util.spec_from_file_location("lint_narration", HERE / "lint-narration.py")
    m = importlib.util.module_from_spec(spec); sys.modules["lint_narration"] = m; spec.loader.exec_module(m); return m

def lint_chapters(series, chs, cfg, voice, quiet=False):
    """Prints the report; returns the number of errors."""
    lm = lint_module(); nerr = check_feature_tags(series, chs) + check_slide_stages(chs)
    for c in chs:
        errs, warns = lm.lint_chapter(c, cfg, voice)
        if not quiet or errs: lm.report(c, errs, warns)
        info = getattr(c, "lint_info", {})
        if not quiet:
            print(f"{c.path.name}: {len(errs)} error(s), {len(warns)} warning(s); {info.get('words', 0)} words, about {info.get('seconds', 0)} s, "
                  f"{info.get('wpm', 0)} wpm ({'measured' if info.get('measured') else 'estimated'})")
        nerr += len(errs)
    return nerr

def feature_ids(series):
    return {f["id"]: f for f in load_toml(HERE / series / "features.toml").get("feature", [])}

def check_feature_tags(series, chs):
    """Errors for `feature:` steps that name an id that is not in features.toml (a typo would hide an untagged feature)."""
    known = feature_ids(series); bad = 0
    for c in chs:
        for st in c.steps:
            if st.verb == "feature":
                for i in shlex.split(st.args.replace(",", " ")):
                    if i not in known: print(f"{c.path.name}:{st.line}: error unknown-feature: '{i}' is not in {series}/features.toml"); bad += 1
                    elif known[i]["status"] == "pending": print(f"{c.path.name}:{st.line}: error pending-feature: '{i}' does not work on the current build; do not demonstrate it"); bad += 1
    return bad

def check_slide_stages(chs):
    """In a slide-only chapter every slide with several reveal states needs exactly states-1 `next:` steps (or none: the reveals are spread evenly)."""
    import present
    bad = 0
    for c in chs:
        if not is_slides_chapter(c): continue
        cur = None; cnt = 0
        def check():
            nonlocal bad
            if cur is not None:
                spec = present.parse_slide(cur.args); n = present.slide_states(spec)
                if spec["kind"] == "code" and spec["stages"] and spec["code"] and max(v for v, _, _ in present.stage_plan(spec)) < len(spec["code"]):
                    print(f"{c.path.name}:{cur.line}: error stages: `stages: {spec['stages']}` never reveals line {max(v for v, _, _ in present.stage_plan(spec)) + 1}..{len(spec['code'])} of the code; end with the last line, or `all`"); bad += 1
                if cnt not in (0, n - 1):
                    print(f"{c.path.name}:{cur.line}: error stages: the '{spec['kind']}' slide has {n} reveal states and needs {n - 1} `next:` steps (or none); it has {cnt}"); bad += 1
        for st in c.steps:
            if st.verb == "slide": check(); cur = st; cnt = 0
            elif st.verb == "next": cnt += 1
        check()
    return bad

def voice_effects(voice, ch):
    """The pronunciation entries (word table and regex rules) that actually apply to this chapter's narration: an unrelated entry added to
    pronounce.toml must not make the chapter stale.  (The audio cache is keyed by the final spoken text, so changed audio is still remade.)"""
    text = "\n".join(s.args for s in ch.steps if s.verb == "say")
    subs = {k: v for k, v in voice.subs.items() if k in text}
    rules = [r for r in voice.rules if re.search(r["pattern"], text)]
    return json.dumps([subs, rules], sort_keys=True)

def chapter_hash(series, ch, cfg, voice, bid, legacy=False):
    """`legacy=True` is the formula before the pronunciation entries were narrowed to the chapter's words: a render made then is still recognized
    as current (until pronounce.toml changes), so introducing the new formula re-renders nothing."""
    if legacy: return sha(ENGINE_VERSION, hashlib.sha256((HERE / "present.py").read_bytes()).hexdigest()[:12], ch.text, bid, json.dumps(cfg, sort_keys=True, default=str),
                          json.dumps(voice.subs, sort_keys=True), json.dumps(voice.rules, sort_keys=True), load_toml(HERE / series / "series.toml").get("title", ""))
    return sha(ENGINE_VERSION, hashlib.sha256((HERE / "present.py").read_bytes()).hexdigest()[:12], ch.text, bid, json.dumps(cfg, sort_keys=True, default=str),
               voice_effects(voice, ch), load_toml(HERE / series / "series.toml").get("title", ""))

def hash_current(hf, series, ch, cfg, voice, bid):
    """Does the stored hash file match the chapter as it is now (new or legacy formula)?"""
    if not hf.exists(): return False
    fn = (lambda lg: slides_hash(series, ch, cfg, voice, lg)) if is_slides_chapter(ch) else (lambda lg: chapter_hash(series, ch, cfg, voice, bid, lg))
    return hf.read_text() in (fn(False), fn(True))

def plan_chapters(series):
    return load_toml(HERE / series / "plan.toml").get("chapter", [])

def status(series, cfg, voice):
    """One line per planned chapter: script, lint, render state (against the script and IDE build), duration, batch."""
    outd = SC / "out" / series
    try: bid = build_id(cfg)
    except SystemExit: bid = None
    have = {c.id: c for c in chapters_of(series, "all")}
    tags = tagged_features(series)
    print(f"{'NN':<4} {'batch':<5} {'script':<7} {'lint':<9} {'render':<9} {'dur':<6} {'feat':<7} {'plan':<5} title")
    tot = dict(script=0, done=0, stale=0)
    for p in plan_chapters(series):
        c = have.get(p["id"]); script = "yes" if c else "-"; lint = render = dur = "-"
        if c:
            tot["script"] += 1
            lm = lint_module(); errs, warns = lm.lint_chapter(c, cfg, voice)
            lint = "clean" if not errs and not warns else f"{len(errs)}E {len(warns)}W"
            stem = f"{c.id}-{c.name}"; hf = outd / f"{stem}.hash"
            if (outd / f"{stem}.mp4").exists():
                ok = bool(bid) and hash_current(hf, series, c, cfg, voice, bid)
                render = "current" if ok else "STALE"; tot["done" if ok else "stale"] += 1
                try: dur = f"{json.loads((outd / f'{stem}.timeline.json').read_text())['duration']:.0f}s"
                except Exception: pass
            else: render = "-"
            declared = {x.strip() for x in c.meta.get("covers", "").split(",") if x.strip()}
            missing = [x for x in p["covers"] if x not in declared and not x.startswith(("guide:", "cmd:", "lesson:", "cli:"))]
        fl = p.get("features", []); ft = f"{sum(1 for x in fl if x in tags)}/{len(fl)}" if fl else "-"
        print(f"{p['id']:<4} {p['batch']:<5} {script:<7} {lint:<9} {render:<9} {dur:<6} {ft:<7} {p['status']:<5} {p['title']}")
    if IGNORED_SCRATCH: print(f"\nignored scratch casts (use --scratch to include): {', '.join(IGNORED_SCRATCH)}")
    print(f"\n{tot['script']} script(s), {tot['done']} rendered and current, {tot['stale']} stale, of {len(plan_chapters(series))} planned")

def heading_ids(path):
    """[(level, normalized text, original)] of the level-2 and level-3 headings."""
    out = []
    for line in Path(path).read_text(errors="ignore").splitlines():
        m = re.match(r"^(#{2,3})\s+(.*\S)\s*$", line)
        if m and not line.startswith("#!"):
            raw = m.group(2); out.append((len(m.group(1)), norm_heading(raw), raw))
    return out

def norm_heading(t):
    t = re.sub(r"^\d+\.\s*", "", t.strip()); return re.sub(r"[^a-z0-9]+", "", t.lower())

CRAW_SOURCES = {"README": "README.md", "ebnf": "docs/ebnf.md", "ui-library": "docs/ui-library.md", "ide-integration": "docs/ide-integration.md",
                "ANDROID": "ANDROID.md", "diagnostics": "docs/diagnostics.md", "rust-language-services": "docs/rust-language-services.md"}

def verify_headings(series):
    """Everything that exists must be owned by a chapter's `covers:` (plan.toml).  Prints what is uncovered; returns the count."""
    repo = HERE.parents[2]
    own = {}
    for s in ("ide", "craw"):
        for p in plan_chapters(s):
            for c in p["covers"]: own.setdefault(c, []).append(f"{s}:{p['id']}")
    bad = 0
    if series == "ide":
        inv = repo / "crates/final-forge/tests/fixtures/gui-inventory.txt"
        prefixes = sorted({m.group(1) for l in inv.read_text().splitlines() if (m := re.match(r"command ([^:|]+):", l))})
        miss = [p for p in prefixes if f"cmd:{p}" not in own]
        print(f"command prefixes: {len(prefixes)} in gui-inventory.txt, {len(miss)} uncovered" + (": " + ", ".join(miss) if miss else "")); bad += len(miss)
        guides = sorted(f.stem for f in (repo / "docs/src/guides").glob("*.markdown"))
        miss = [g for g in guides if f"guide:{g}" not in own]
        print(f"guides: {len(guides)} in docs/src/guides, {len(miss)} uncovered" + (": " + ", ".join(miss) if miss else "")); bad += len(miss)
    else:
        craw = Path(os.environ.get("CRAW_REPO", "/mnt/c/Code/Craw"))
        if not craw.exists(): craw = HOME / "code/Craw"
        if not craw.exists(): sys.exit("Craw repository not found (set CRAW_REPO)")
        for prefix, rel in CRAW_SOURCES.items():
            f = craw / rel
            if not f.exists(): print(f"{rel}: not found, skipped"); continue
            hs = heading_ids(f); covered = {norm_heading(c.split("#", 1)[1]) for c in own if c.startswith(prefix + "#")}
            miss, parent_ok = [], True
            for lvl, n, raw in hs:
                if lvl == 2: parent_ok = n in covered
                if n in covered or (lvl == 3 and parent_ok): continue
                miss.append(raw)
            print(f"{rel}: {len(hs)} headings, {len(miss)} uncovered" + (": " + "; ".join(miss[:12]) + (" ..." if len(miss) > 12 else "") if miss else "")); bad += len(miss)
        cli = ["new", "run", "build", "transpile", "repl", "lsp", "dap"]; miss = [c for c in cli if f"cli:{c}" not in own]
        print(f"cli commands: {len(cli)}, {len(miss)} uncovered" + (": " + ", ".join(miss) if miss else "")); bad += len(miss)
        les = sorted(f.name[6:8] for f in (craw / "tutorial-project/lessons").glob("lesson[0-9][0-9]_*.craw"))
        miss = [l for l in les if f"lesson:{l}" not in own]
        print(f"tour lessons: {len(les)}, {len(miss)} uncovered" + (": " + ", ".join(miss) if miss else "")); bad += len(miss)
        guides = ["craw", "craw-cli", "craw-diagnostics", "craw-grammar", "craw-language", "craw-ui-library"]; miss = [g for g in guides if f"guide:{g}" not in own]
        print(f"IDE guides about Craw: {len(guides)}, {len(miss)} uncovered" + (": " + ", ".join(miss) if miss else "")); bad += len(miss)
    print("verify-coverage: " + ("everything is owned" if not bad else f"{bad} item(s) uncovered"))
    return bad

def tagged_features(series):
    """{feature id: [(chapter file stem, video seconds or None, 'rendered'|'written')]} from the rendered timelines and the written scripts."""
    out = {}; outd = SC / "out" / series
    if not outd.exists(): outd = HERE.parents[1] / "screencast" / "out" / series       # on the host: the copy under docs/screencast/out
    rendered = set()
    for tlf in sorted(outd.glob("*.timeline.json")) if outd.exists() else []:
        try: tl = json.loads(tlf.read_text())
        except Exception: continue
        stem = tlf.name[:-len(".timeline.json")]
        if "features" not in tl: continue                  # rendered before tagging existed: the script's tags count until it is re-rendered
        rendered.add(stem)
        segs = plan_segments(tl); card = tl.get("card_s", CARD_S)
        for f in tl.get("features", []):
            for i in f["ids"]: out.setdefault(i, []).append((stem, round(out_time(f["t"], segs) + card, 1), "rendered"))
    for c in chapters_of(series, "all"):
        stem = f"{c.id}-{c.name}"
        if stem in rendered: continue
        for st in c.steps:
            if st.verb == "feature":
                for i in shlex.split(st.args.replace(",", " ")): out.setdefault(i, []).append((stem, None, "written"))
    return out

def verify(series, flags=()):
    """Feature-level coverage: every feature in <series>/features.toml must be tagged by a `feature:` step (the moment it is shown running
    or in use) in some written or rendered chapter.  Prints counts, per-chapter progress and, with --list, every untagged feature;
    exit status 1 while any working or live feature is untagged.  `verify --headings` is the older heading-level check."""
    if "--headings" in flags: return verify_headings(series)
    feats = load_toml(HERE / series / "features.toml").get("feature", [])
    if not feats: print("no features.toml"); return 1
    tags = tagged_features(series)
    known = {f["id"] for f in feats}
    unknown = sorted(i for i in tags if i not in known)
    total = len(feats); pend = [f for f in feats if f["status"] == "pending"]
    scope = [f for f in feats if f["status"] != "pending"]
    done = [f for f in scope if f["id"] in tags]; todo = [f for f in scope if f["id"] not in tags]
    print(f"{series}: {total} features: {len(scope)} to demonstrate ({sum(f['status'] == 'working' for f in scope)} verified on the current build, {sum(f['status'] == 'live' for f in scope)} shown in the IDE or on slides), "
          f"{len(pend)} pending (not demonstrable yet)")
    print(f"  tagged: {len(done)}   untagged: {len(todo)}   unknown tags: {len(unknown)}")
    if unknown: print("  unknown ids: " + ", ".join(unknown[:10]))
    per = {}
    for f in scope: per.setdefault(f["chapter"], [0, 0]); per[f["chapter"]][1] += 1; per[f["chapter"]][0] += f["id"] in tags
    left = [(c, a, b) for c, (a, b) in per.items() if a < b]
    print(f"  chapters complete: {len(per) - len(left)} of {len(per)}")
    if "--chapters" in flags:
        for c, (a, b) in sorted(per.items()): print(f"    {c}: {a}/{b} tagged" + ("" if a < b else "  complete"))
    elif "--list" in flags:
        for c, a, b in left: print(f"    {c}: {a}/{b} tagged" + ("" if "--list" not in flags else "  missing: " + ", ".join(f['id'] for f in scope if f['chapter'] == c and f['id'] not in tags)))
    if "--tagged" in flags:
        for f in done:
            for stem, t, kind in tags[f["id"]]: print(f"    {f['id']}  {stem}  " + (f"{int(t // 60)}:{t % 60:04.1f}" if t is not None else "(script, not rendered)"))
    for f in pend: print(f"  pending: {f['id']} ({f['source']}): {f.get('note', '')[:90]}")
    return 1 if (todo or unknown) else 0

def render_features(series):
    """FEATURES.md of a series, generated from features.toml: one row per feature."""
    feats = load_toml(HERE / series / "features.toml").get("feature", []); plan = {p["file"][:-5]: p for p in plan_chapters(series)}
    L = [f"# {series.upper() if series == 'ide' else 'Craw'} series: feature inventory", "",
         f"<!-- generated by `./run.sh {series} features` from features.toml: edit features.toml, not this file -->", "",
         f"{len(feats)} features, one row each. A feature counts as demonstrated only when a chapter has a `feature: <id>` step at the moment it is **shown running or in "
         "use** (a typed snippet with its result visible, or a UI interaction); a spoken mention is not a demonstration. `./run.sh " + series + " verify` fails while any "
         "feature that can be shown is untagged and reports the chapter and the video time of each demonstration.", "",
         "Status: `working` = the snippet was run on the current build; `pending` = does not work on the current build, do not demonstrate; `live` = shown in the IDE or on a slide, not run by the tooling.", ""]
    cur = None
    for f in feats:
        if f["chapter"] != cur:
            cur = f["chapter"]; p = plan.get(cur, {})
            L += ["", f"## {cur}: {p.get('title', '')}", "", "| Feature id | Source | Status | Visual | Snippet or action |", "|---|---|---|---|---|"]
        snip = f["snippet"].strip().replace("|", "\\|").replace("\n", "<br>")
        if len(snip) > 220: snip = snip[:217] + "..."
        L.append(f"| `{f['id']}` | {f['source']} | {f['status']}{' (' + f['note'][:60] + ')' if f.get('note') else ''} | {f.get('visual', '')[:60]} | `{snip}` |" if f.get("backend") in ("interp", "interp-error", "compiled", "compiled-error", "transpile", "cli", "cli-interactive", "ui", "lesson")
                 else f"| `{f['id']}` | {f['source']} | {f['status']} | {f.get('visual', '')[:60]} | {f.get('name') or snip[:100]} |")
    (HERE / series / "FEATURES.md").write_text("\n".join(L) + "\n")
    log(f"wrote {series}/FEATURES.md ({len(feats)} features)")

def render_plan(series):
    """COVERAGE.md of a series, generated from plan.toml: the authoring work orders, grouped in batches."""
    d = load_toml(HERE / series / "plan.toml"); stc = load_toml(HERE / series / "series.toml")
    chs = d["chapter"]; batches = {b["id"]: b["name"] for b in d["batch"]}
    head = {"ide": "IDE series", "craw": "Craw series"}[series]
    L = [f"# {head}: coverage plan and authoring work orders", "",
         "<!-- generated by `./run.sh " + series + " plan` from plan.toml: edit plan.toml, not this file -->", "",
         f"{len(chs)} chapters in {len(batches)} batches. One author takes one batch (6 to 10 chapters) and writes its `.cast` files; chapters share only the "
         "settings and the pronunciation table, so batches can be written in parallel. Read `../README.md` (the format and the action reference) and "
         "`../NARRATION.md` (the voice) first. `FEATURES.md` lists every feature once with its snippet or action. A feature is demonstrated only when a `feature:` step tags the "
         "moment it is shown running or in use (a spoken mention does not count). `./run.sh " + series + " verify` fails until every feature that can be shown is tagged; "
         "`status` shows progress per chapter.", ""]
    if series == "craw":
        L += ["**Slide-only language chapters.** The chapters marked `mode: slides` need no IDE and no recording: they render from slide pictures and narration in about a minute "
              "(`./run.sh craw chapter NN`), the code output on every code slide is produced by the real `craw` at render time (`run: yes`), and the features are tagged with `feature:` "
              "steps. `16-broadcasting-operators-part1.cast` is the model: copy its structure. Chapters marked `recorded` need the IDE (the designer, the language server, diagnostics).", ""]
        L += ["**Philosophy first.** Every chapter opens with the problem the feature answers and the idea behind the design, then demonstrates it, then states "
              "the honest limit. Features that do not exist yet are marked *pending* and are not demonstrated.", ""]
    else:
        L += ["**Why before how.** Every chapter says what the feature is for before it shows how. Features that cannot run on dn1 headlessly (a second machine, a "
              "phone, a provider key) get an honest visual treatment, stated in the chapter's work order.", ""]
    L += ["Status: `done` (rendered and reviewed), `todo`, `pending` (waits for a feature). `covers:` lists what the chapter must introduce (concrete nouns "
          "the narration names); the exact feature ids to tag are listed per chapter below and in `FEATURES.md`.", ""]
    feats = {f["id"]: f for f in load_toml(HERE / series / "features.toml").get("feature", [])}
    if series == "ide":
        areas = [("Database workbench", lambda t, b: 43 <= int(t["id"]) <= 50), ("UML and diagrams", lambda t, b: 51 <= int(t["id"]) <= 53),
                 ("Remote development (SSH, WSL, dev containers)", lambda t, b: 59 <= int(t["id"]) <= 62), ("Version control (git)", lambda t, b: 54 <= int(t["id"]) <= 58)]
        L += ["## Priority areas (dedicated concept chapters)", ""]
        for name, fn in areas:
            ms = [x for x in chs if fn(x, batches)]
            L.append(f"- **{name}:** " + "; ".join(f"{x['id']} {x['title']}" for x in ms))
        L += ["", "The rest of the IDE is covered by the concept chapters of the other batches, and by the fast-paced **reference tours** (batches 9 and 10) that give every remaining "
              "command, tool window, tool bar button and editor key a demonstration slot. A tour tags many ids in one pass: show each entry's menu item or dialog briefly, or cover groups "
              "of equivalent commands on one slide where showing each running is not possible.", ""]
    for bid in sorted(batches):
        L += [f"## Batch {bid}: {batches[bid]}", ""]
        L += ["| NN | Chapter | Minutes | Features | Status |", "|---|---|---|---|---|"]
        for c in [c for c in chs if c["batch"] == bid]:
            L.append(f"| {c['id']} | [{c['title']}](#chapter-{c['id']}) | {c['minutes']} | {len(c.get('features', []))} | {c['status']} |")
        L.append("")
        for c in [c for c in chs if c["batch"] == bid]:
            L += [f"### Chapter {c['id']}: {c['title']} <a id=\"chapter-{c['id']}\"></a>", "",
                  f"- **File:** `{series}/chapters/{c['file']}`  **Target:** {c['minutes']} min  **Status:** {c['status']}"
                  + (f"  **Mode:** {c['mode']}" + (" (header `mode: slides`: no IDE, no recording; see README, \"Slide-only chapters\")" if c['mode'] == 'slides' else " (recorded in the IDE)") if c.get('mode') else ""),
                  f"- **Goal:** {c['goal']}"]
            if c.get("story"): L.append(f"- **Story:** {c['story']}")
            L += [f"- **Sample project:** {c['sample']}", f"- **State to set up:** {c['state']}",
                  f"- **Read:** {'; '.join(c['sources'])}", f"- **Visuals:** {c['visuals']}",
                  f"- **Features to demonstrate** ({len(c.get('features', []))}); tag each with a `feature:` step at the moment it is shown running or in use:", ""]
            for fid in c.get("features", []):
                f = feats.get(fid, {}); mark = " **PENDING: do not demonstrate**" if f.get("status") == "pending" else ""
                label = f.get("name") or fid
                L.append(f"  - `{fid}`{mark}: {label if f.get('name') else ''} ({f.get('source', '')}){' [' + f.get('visual', '')[:70] + ']' if series == 'craw' and f.get('visual') else ''}"
                         + (f"  **Recipe:** {f['recipe']}" if f.get("recipe") and c.get("mode") == "slides" else ""))
                if series == "craw" and f.get("snippet") and f.get("backend") in ("interp", "interp-error", "compiled", "compiled-error", "transpile", "cli", "cli-interactive", "ui") and f.get("status") != "pending":
                    L += ["", "    ```" + ("sh" if f["backend"].startswith("cli") else "python"), *["    " + ln for ln in f["snippet"].split("\n")], "    ```"]
                    if f.get("backend", "").endswith("error"): L.append("    (expected result: an error message: show it and say why)")
                    L.append("")
            L.append("")
    (HERE / series / "COVERAGE.md").write_text("\n".join(L))
    log(f"wrote {series}/COVERAGE.md ({len(chs)} chapters)")

def main():
    a = sys.argv[1:]
    if len(a) < 2: sys.exit(__doc__)
    series, mode = a[0], a[1]
    if mode in ("record", "dry", "probe") and os.environ.get("SC_NS") != "1" and os.environ.get("SC_NS") != "off":
        # Isolation between authors: a private mount namespace in which /tmp/Projects and /tmp/ffcast are this author's own folders
        # (the paths shown in the video stay the same, and nothing is shared with a concurrent run).
        # The two folders are unique to this run (SC_HOME/runs/<time>-<pid>/): nothing is left over from an earlier run (a `cp -r` cannot nest copies)
        # and two runs of one SC_HOME never share a project folder.
        rd = SC / "runs" / f"{time.strftime('%m%d-%H%M%S')}-{os.getpid()}"
        for d in ("projects", "ffcast"): (rd / d).mkdir(parents=True, exist_ok=True)
        os.environ["SC_NS"] = "1"; os.environ["SC_RUN_DIR"] = str(rd); Path("/tmp/Projects").mkdir(exist_ok=True); Path("/tmp/ffcast").mkdir(exist_ok=True)
        script = 'mount --bind "$1" /tmp/Projects && mount --bind "$2" /tmp/ffcast && shift 2 && exec "$@"'
        os.execvp("unshare", ["unshare", "--user", "--map-root-user", "--mount", "sh", "-c", script, "sh", str(rd / "projects"), str(rd / "ffcast"), sys.executable, *sys.argv])
    which = a[2] if len(a) > 2 and not a[2].startswith("--") else "all"
    flags = {x for x in a if x.startswith("--")}
    if not (HERE / series).is_dir(): sys.exit(f"no series '{series}'")
    cfg = settings(series)
    chs = chapters_of(series, which)
    if which != "all" and not chs and mode in ("synth", "record", "dry", "remix", "captions", "lint", "list"):
        sys.exit(f"no chapter {which} in {series}" + (f" (scratch casts are ignored unless --scratch: {', '.join(f for f in IGNORED_SCRATCH if f.split('-')[0].lstrip('0') in which.replace(' ', '').split(','))})" if IGNORED_SCRATCH else ""))
    voice = Voice(cfg, series)
    if mode == "list":
        for c in chs: print(f"{c.id}  {c.title}  [{sum(s.verb == 'say' for s in c.steps)} say, {len(c.steps)} steps]  project={c.meta.get('project', 'none')}")
    elif mode == "synth":
        if "--no-lint" not in flags and lint_chapters(series, chs, cfg, voice, quiet=True): sys.exit("narration lint failed (see above); fix it or use --no-lint")
        tot = 0
        for c in chs:
            d = sum(wav_len(voice.wav(s.args)) for s in c.steps if s.verb == "say"); tot += d
            print(f"{c.id} {c.title}: {d:.1f}s of narration")
        log(f"{voice.synthesized} line(s) synthesized this run; total {tot:.0f}s")
    elif mode == "record":
        if "--no-lint" not in flags and lint_chapters(series, chs, cfg, voice, quiet=True): sys.exit("narration lint failed (see above); fix it or use --no-lint")
        bid = build_id(cfg); res = {}; failed = {}
        for c in chs:
            try: res[c.id] = record(series, c, cfg, voice, "--force" in flags, False, "--no-card" not in flags, bid)
            except Exception as e: failed[c.id] = str(e); log(f"chapter {c.id} FAILED: {str(e).splitlines()[0] if str(e) else type(e).__name__}")
        log(f"tts lines synthesized this run: {voice.synthesized}; chapters: {res}")
        if which == "all" and not failed: combine(series, cfg, chapters_of(series, "all"))
        exit_on_failures(failed)
    elif mode == "dry":
        bid = build_id(cfg); failed = {}
        for c in chs:
            try: record(series, c, cfg, voice, dry=True, bid=bid)
            except Exception as e: failed[c.id] = str(e); log(f"chapter {c.id} FAILED: {str(e).splitlines()[0] if str(e) else type(e).__name__}")
        exit_on_failures(failed)
    elif mode == "remix":
        for c in chs: remix(series, c, cfg, voice)
        log(f"tts lines synthesized this run: {voice.synthesized}")
    elif mode == "captions":
        for c in chs: captions_only(series, c, cfg)
    elif mode == "combine":
        combine(series, cfg, chapters_of(series, "all"))
    elif mode == "probe":
        probe(series, cfg)
    elif mode == "lint":
        sys.exit(1 if lint_chapters(series, chs, cfg, voice) else 0)
    elif mode == "status":
        status(series, cfg, voice)
    elif mode == "verify":
        sys.exit(1 if verify(series, flags) else 0)
    elif mode == "features":
        render_features(series)
    elif mode == "plan":
        render_plan(series)
    else:
        sys.exit(__doc__)

if __name__ == "__main__":
    main()
