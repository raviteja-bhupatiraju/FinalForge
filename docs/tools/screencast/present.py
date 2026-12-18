"""Presentation rendering for the screencasts (Pillow): overlays, slides, code cards, title and end cards.

Everything is drawn at the capture size (the logical 1600x900 desktop times the display scale) so that it stays crisp when
the final scaling happens once, at the end.  The visual language is one dark palette shared by cards, slides and overlays; the
only motion is a fade or a reveal (the engine animates them with ffmpeg)."""
import functools, re
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

PAL = dict(bg="#161a20", bg2="#1d232c", surface="#232a35", line="#344052", text="#e8edf3", muted="#8a96a6", accent="#4aa3ff",
           warm="#ffb000", green="#5ec28f", red="#ef6b6b")
FONT_DIR = "/usr/share/fonts/truetype/dejavu/"

EMOJI_FONT = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"
EMOJI_RE = re.compile("([\U0001F000-\U0001FAFF][\uFE0F\u200D\U0001F000-\U0001FAFF]*)")

@functools.lru_cache(maxsize=256)
def emoji_image(seq, height):
    """A color emoji as an RGBA image `height` px tall: the bitmap font only exists at size 109, so it is drawn there and scaled."""
    big = ImageFont.truetype(EMOJI_FONT, 109)
    im = Image.new("RGBA", (int(big.getlength(seq)) + 8, 140), (0, 0, 0, 0))
    ImageDraw.ImageDraw(im).text((0, 0), seq, font=big, embedded_color=True)
    im = im.crop(im.getbbox() or (0, 0, 1, 1))
    return im.resize((max(1, int(im.width * height / im.height)), int(height)), Image.LANCZOS)

class Draw(ImageDraw.ImageDraw):
    """ImageDraw that draws emoji (outside the text fonts' coverage) with the color emoji font; plain text takes the normal path."""
    def _parts(self, text):
        return [(s, bool(i % 2)) for i, s in enumerate(EMOJI_RE.split(text)) if s]

    def _adv(self, seg, is_emoji, font):
        return font.size * 1.25 if is_emoji else super().textlength(seg, font=font)

    def textlength(self, text, font=None, *a, **k):
        if not EMOJI_RE.search(text): return super().textlength(text, font=font, *a, **k)
        return sum(self._adv(s, e, font) for s, e in self._parts(text))

    def text(self, xy, text, fill=None, font=None, anchor=None, *a, **k):
        if not isinstance(text, str) or not EMOJI_RE.search(text): return super().text(xy, text, fill=fill, font=font, anchor=anchor, *a, **k)
        x, y = xy; h, v = (anchor or "la")[0], (anchor or "la")[1]
        parts = self._parts(text); total = sum(self._adv(s, e, font) for s, e in parts)
        x -= {"l": 0, "m": total / 2, "r": total}[h]
        top, bottom = super().textbbox((0, y), "Ag", font=font, anchor="l" + v)[1::2]
        for s, e in parts:
            if e:
                im = emoji_image(s, int(font.size * 1.15))
                self._image.paste(im, (int(x + (font.size * 1.25 - im.width) / 2), int((top + bottom) / 2 - im.height / 2)), im)
            else: super().text((x, y), s, fill=fill, font=font, anchor="l" + v)
            x += self._adv(s, e, font)

def font(size, bold=False, mono=False):
    name = "DejaVuSansMono" if mono else "DejaVuSans"
    return ImageFont.truetype(FONT_DIR + name + ("-Bold" if bold else "") + ".ttf", int(size))

def wrap(text, f, maxw, d):
    out, cur = [], ""
    for w in text.split():
        t = (cur + " " + w).strip()
        if d.textlength(t, font=f) > maxw and cur: out.append(cur); cur = w
        else: cur = t
    return out + [cur]

def background(W, H, S, kind="gradient"):
    im = Image.new("RGB", (W, H), PAL["bg"])
    if kind == "gradient":
        top, bot = Image.new("RGB", (1, 2)), None
        d = Draw(im)
        for y in range(0, H, 4):
            t = y / H; c = tuple(int(a + (b - a) * t) for a, b in zip((0x1b, 0x21, 0x2a), (0x13, 0x16, 0x1c)))
            d.rectangle([0, y, W, y + 4], fill=c)
        for x in range(0, W, int(40 * S)):                                     # a very faint dot grid, as in the form designer
            for y in range(0, H, int(40 * S)):
                d.point((x, y), fill="#222a35")
    return im

# ---------------------------------------------------------------------------------------------------- overlays
def overlay_png(ov, W, H, S, path):
    """Transparent full-size PNG for one overlay (caption, lower, keys, highlight, callout, label)."""
    im = Image.new("RGBA", (W, H), (0, 0, 0, 0)); d = Draw(im)
    k = ov["kind"]
    if k == "caption":
        f = font(17 * S, True); lines = wrap(ov["text"], f, W * 0.7, d)
        lh = int(f.size * 1.35); bw = max(d.textlength(l, font=f) for l in lines) + 44 * S
        bh = lh * len(lines) + 24 * S; x0 = (W - bw) / 2; y0 = H - bh - 60 * S
        d.rounded_rectangle([x0, y0, x0 + bw, y0 + bh], radius=14 * S, fill=(20, 24, 31, 228))
        for i, l in enumerate(lines):
            d.text((W / 2, y0 + 12 * S + i * lh), l, font=f, fill=(255, 255, 255, 255), anchor="ma")
    elif k == "highlight":
        x, y, w, h = [v * S for v in ov["rect"]]; p = 6 * S
        d.rounded_rectangle([x - p, y - p, x + w + p, y + h + p], radius=8 * S, outline=(255, 176, 0, 255), width=int(3.5 * S))
    elif k == "lower":
        f1, f2 = font(22 * S, True), font(15 * S)
        t1, t2 = ov["text"], ov.get("sub", "")
        w1 = d.textlength(t1, font=f1); w2 = d.textlength(t2, font=f2) if t2 else 0
        bw = max(w1, w2) + 48 * S; bh = (60 if t2 else 40) * S
        x0, y0 = 56 * S, H - 110 * S - bh
        d.rounded_rectangle([x0, y0, x0 + bw, y0 + bh], radius=10 * S, fill=(22, 26, 32, 236))
        d.rectangle([x0, y0 + 6 * S, x0 + 6 * S, y0 + bh - 6 * S], fill=PAL["accent"])
        d.text((x0 + 24 * S, y0 + 9 * S), t1, font=f1, fill=PAL["text"])
        if t2: d.text((x0 + 24 * S, y0 + 38 * S), t2, font=f2, fill=PAL["muted"])
    elif k == "keys":
        keys = [p.strip()[:1].upper() + p.strip()[1:] for p in re.split(r"\+", ov["text"]) if p.strip()]
        f = font(20 * S, True); gap = 10 * S; widths = [d.textlength(x, font=f) + 36 * S for x in keys]
        total = sum(widths) + gap * (len(keys) - 1); x = W - total - 60 * S; y = H - 140 * S; kh = 46 * S
        for kname, w in zip(keys, widths):
            d.rounded_rectangle([x, y + 4 * S, x + w, y + kh + 4 * S], radius=8 * S, fill=(8, 10, 14, 220))
            d.rounded_rectangle([x, y, x + w, y + kh], radius=8 * S, fill=(236, 240, 246, 245), outline=(120, 132, 148, 255), width=max(1, S))
            d.text((x + w / 2, y + kh / 2), kname, font=f, fill=(24, 30, 40, 255), anchor="mm"); x += w + gap
    elif k == "callout":
        x, y, w, h = [v * S for v in ov["rect"]]
        ax, ay = x + w / 2, y + h / 2                                    # the anchor: the center of the target
        badge = ov.get("badge")
        f = font(17 * S, True); text = ov["text"]
        lines = wrap(text, f, 330 * S, d); lh = int(f.size * 1.3)
        bw = max(d.textlength(l, font=f) for l in lines) + 30 * S; bh = lh * len(lines) + 20 * S
        above = ay - h / 2 - 90 * S > 0                                   # label above the target when there is room
        lx = min(max(ax - bw / 2 + 60 * S, 20 * S), W - bw - 20 * S)
        ly = (y - 70 * S - bh) if above else (y + h + 70 * S)
        ly = min(max(ly, 20 * S), H - bh - 20 * S)
        tipy = y - 8 * S if above else y + h + 8 * S
        d.line([(lx + bw / 2, ly + (bh if above else 0)), (ax, tipy)], fill=PAL["warm"], width=int(3 * S))
        d.ellipse([ax - 6 * S, tipy - 6 * S, ax + 6 * S, tipy + 6 * S], fill=PAL["warm"])
        d.rounded_rectangle([lx, ly, lx + bw, ly + bh], radius=10 * S, fill=(22, 26, 32, 240), outline=PAL["warm"], width=int(2 * S))
        tx = lx + 15 * S
        if badge:
            r = 15 * S; cx, cy = lx - 4 * S, ly + bh / 2
            d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=PAL["warm"])
            d.text((cx, cy), str(badge), font=font(17 * S, True), fill="#1b1b1b", anchor="mm")
        for i, l in enumerate(lines): d.text((tx, ly + 10 * S + i * lh), l, font=f, fill=PAL["text"])
    im.save(path)

# ---------------------------------------------------------------------------------------------------- slides
MONO_COLS = {"symbol", "operator", "example", "result", "code", "expression", "output", "syntax", "craw", "rust", "snippet"}

def parse_range(tok):
    """'3-9' -> [3..9]; '4' -> [4]"""
    out = []
    for part in re.findall(r"\d+(?:\s*-\s*\d+)?", tok):
        a, _, b = part.partition("-")
        out += list(range(int(a), int(b or a) + 1))
    return out

def split_cells(v):
    """Split a `row:`/`step:`/`cols:` value at bars; `\\|` is a literal bar inside a cell."""
    return [c.strip().replace("\0", "|") for c in v.replace("\\|", "\0").split("|")]

def parse_slide(args):
    """`kind [for N]` then indented lines: `key: value`, `- bullet`, `> code line`, `row: a | b`, `step: expr | note | result`.
    Keys: title subtitle lang caption highlight stages run via expect file lines reveal cols row step flow left right output prelude."""
    lines = args.split("\n")
    head = lines[0].strip(); dur = None
    m = re.search(r"\bfor\s+([\d.]+)\s*$", head)
    if m: dur = float(m.group(1)); head = head[:m.start()].strip()
    spec = dict(kind=head or "title", bullets=[], code=[], dur=dur, flows=[], left=None, right=None, title="", subtitle="", lang="python", hl=[],
                output=[], stages="", until="", run=False, code2=[], run2="", via="interp", expect=None, file="", lines="", reveal="", cols=[], rows=[], steps=[], rust=[])
    for raw in lines[1:]:
        t = raw.strip()
        if t.startswith("- "): spec["bullets"].append(t[2:].strip())
        elif t.startswith(">>"): spec["code2"].append(raw.strip()[3:] if raw.strip().startswith(">> ") else raw.strip()[2:])
        elif t.startswith(">"): spec["code"].append(raw.strip()[2:] if raw.strip().startswith("> ") else raw.strip()[1:])
        elif ":" in t:
            k, _, v = t.partition(":"); k, v = k.strip().lower(), v.strip()
            if k in ("title", "subtitle", "lang", "caption", "stages", "file", "lines", "reveal", "via", "until", "run2", "label", "label2"): spec[k] = v
            elif k == "run": spec["run"] = v.lower() not in ("no", "false", "off")
            elif k == "expect": spec["expect"] = v
            elif k == "highlight": spec["hl"] = parse_range(v)
            elif k == "flow": spec["flows"].append([p.strip() for p in re.split(r"\s+-(?:\[[^\]]*\])?>\s+", v)] if False else flow_parts(v))
            elif k == "output": spec["output"] = [p for p in v.split("|")]
            elif k in ("left", "right"): spec[k] = split_cells(v)
            elif k == "cols": spec["cols"] = split_cells(v)
            elif k == "row": spec["rows"].append(split_cells(v))
            elif k == "step": spec["steps"].append(split_cells(v))
            elif k == "dur": spec["dur"] = float(v)
    return spec

def flow_parts(v):
    """'A -[label]-> B -> C' -> [('A', None), ('B', 'label'), ('C', None)] where label belongs to the arrow INTO the box."""
    toks = re.split(r"\s+(?:-\[([^\]]*)\]->|->)\s+", v.strip())
    out = [(toks[0].strip(), None)]
    for i in range(1, len(toks), 2):
        out.append((toks[i + 1].strip(), toks[i]))
    return out

def stage_plan(spec):
    """For a code slide: [(visible_lines, highlighted_lines, show_output)] per state."""
    n = len(spec["code"]); out = []; has_out = bool(spec["output"]) or bool(spec["run"])
    toks = [t.strip() for t in spec["stages"].split(",") if t.strip()]
    if not toks:
        out = [(n, list(spec["hl"]), not has_out)]
        if has_out: out.append((n, list(spec["hl"]), True))
        return out
    vis, outp = 0, False
    for t in toks:
        if t.lower() in ("output", "out"): outp = True; out.append((vis, [], True)); continue
        lines = list(range(1, n + 1)) if t.lower() == "all" else parse_range(t)
        vis = max([vis] + lines); out.append((vis, lines, outp))
    if has_out and not outp: out.append((vis, [], True))
    return out

def slide_states(spec):
    """How many reveal states the slide has (each is one picture, faded in over the previous one)."""
    k = spec["kind"]
    if k == "bullets": return max(1, len(spec["bullets"]))
    if k == "diagram": return max(1, sum(len(f) for f in spec["flows"]))
    if k == "compare": return 2
    if k == "code" and spec["code2"]: return 3            # Craw alone, Craw and the second language, then the shared output
    if k == "code": return len(stage_plan(spec))
    if k == "rust": return 2
    if k == "table": return max(1, len(spec["rows"])) if spec["reveal"] == "rows" else 1
    if k == "steps": return max(1, len(spec["steps"]))
    return 1

def _title(d, spec, W, S, y=60):
    if spec["title"]:
        d.text((90 * S, y * S), spec["title"], font=font(38 * S, True), fill=PAL["text"])
        d.rectangle([90 * S, (y + 56) * S, 160 * S, (y + 60) * S], fill=PAL["accent"])
    if spec["subtitle"]:
        d.text((90 * S, (y + 74) * S), spec["subtitle"], font=font(20 * S), fill=PAL["muted"])

def fit_font(d, lines, maxw, maxh, start=26, lo=11, mono=True, lh=1.5):
    """The largest font (logical size, down to `lo`) at which every line fits maxw and all lines fit maxh.  Returns (font, line height).
    A snippet that does not fit even at `lo` is an error: split it over two slides."""
    sz = start
    while sz >= lo:
        f = font(sz * S_GLOBAL[0], mono=mono)
        w = max([d.textlength(l, font=f) for l in lines] + [0])
        if w <= maxw and len(lines) * sz * lh * S_GLOBAL[0] <= maxh: return f, int(sz * lh * S_GLOBAL[0])
        sz -= 1
    raise ValueError(f"the text does not fit a slide even at {lo} px ({len(lines)} lines, widest {max(len(l) for l in lines)} characters): split it over two slides")
S_GLOBAL = [1]

def highlight_code(code, lang):
    """[(line_tokens)] with colors; Pygments (Python lexer for Craw, a Rust lexer for the transpiled Rust)."""
    from pygments import lex
    from pygments.lexers import get_lexer_by_name
    from pygments.token import Token
    lex_name = {"craw": "python", "rfm": "ini", "crawform": "ini", "sh": "bash", "text": "text"}.get(lang, lang)
    try: lexer = get_lexer_by_name(lex_name)
    except Exception: lexer = get_lexer_by_name("text")
    col = {Token.Keyword: "#c792ea", Token.Name.Function: "#82aaff", Token.Name.Class: "#ffcb6b", Token.Literal.String: "#c3e88d",
           Token.Literal.Number: "#f78c6c", Token.Comment: "#6c7a8b", Token.Operator: "#89ddff", Token.Name.Builtin: "#82aaff",
           Token.Name.Decorator: "#ffcb6b", Token.Name.Namespace: "#ffcb6b"}
    def color(tt):
        while tt is not Token:
            if tt in col: return col[tt]
            tt = tt.parent
        return PAL["text"]
    lines, cur = [], []
    for tt, val in lex("\n".join(code) + "\n", lexer):
        parts = val.split("\n")
        for i, p in enumerate(parts):
            if i > 0: lines.append(cur); cur = []
            if p: cur.append((p, color(tt)))
    if cur: lines.append(cur)
    while len(lines) < len(code): lines.append([])
    return lines[:len(code)]

def panel_need(d, lines, w, avail, start, numbers=True, top=44):
    """Height a panel needs for these lines at the font that fits (fit_font), so panels hug their content."""
    f, lh = fit_font(d, [("00 " if numbers else "") + l for l in lines], w, avail, start, 11, lh=1.5 if len(lines) <= 14 else 1.28)
    return int(top * S_GLOBAL[0] + len(lines) * lh + 30 * S_GLOBAL[0])

def _code_panel(d, x0, y0, pw, ph, code, lang, hl, vis, S, label=None, numbers=True, fontsize=26):
    """A syntax-highlighted listing in the panel (x0, y0, pw, ph) (physical px); lines beyond `vis` are not drawn yet; the font is fitted
    to the whole listing so nothing moves when later lines appear."""
    d.rounded_rectangle([x0, y0, x0 + pw, y0 + ph], radius=14 * S, fill="#10141a", outline=PAL["line"], width=max(1, int(S)))
    top = y0 + (44 * S if label else 24 * S)
    if label: d.text((x0 + 22 * S, y0 + 12 * S), label, font=font(14 * S, True), fill=PAL["green"] if label in ("OUTPUT", "RUST") else PAL["accent"])
    f, lh = fit_font(d, [("00 " if numbers else "") + l for l in code], pw - 50 * S, ph - (top - y0) - 24 * S, fontsize, 11, lh=1.5 if len(code) <= 14 else 1.28)
    toks = highlight_code(code, lang); y = top
    for i, line in enumerate(toks):
        if i < vis:
            if (i + 1) in hl:
                d.rectangle([x0 + 6 * S, y - 4 * S, x0 + pw - 6 * S, y + lh - 10 * S], fill="#27324a")
                d.rectangle([x0 + 6 * S, y - 4 * S, x0 + 12 * S, y + lh - 10 * S], fill=PAL["warm"])
            x = x0 + 22 * S
            if numbers: d.text((x, y), str(i + 1).rjust(2), font=f, fill="#4a566a"); x += d.textlength("00 ", font=f)
            for text, c in line: d.text((x, y), text, font=f, fill=c); x += d.textlength(text, font=f)
        y += lh

def wrap_chars(d, line, f, maxw):
    """Break one long line at character level (after spaces where possible) so that each piece is at most maxw wide; continuation lines are indented."""
    out, cur = [], ""
    for ch in line:
        if d.textlength(cur + ch, font=f) > maxw and cur:
            cut = cur.rfind(" ", len(cur) // 2)
            if cut > 0: out.append(cur[:cut]); cur = "  " + cur[cut + 1:]
            else: out.append(cur); cur = "  "
        cur += ch
    return out + [cur]

def fit_wrapped(d, lines, maxw, maxh, start=30, lo=11):
    """Like fit_font, but long lines are wrapped instead of shrinking the font below what stays readable; returns (font, line height, lines)."""
    for sz in range(start, lo - 1, -1):
        f = font(sz * S_GLOBAL[0], mono=True); lh = int(sz * 1.5 * S_GLOBAL[0])
        wrapped = [piece for l in lines for piece in wrap_chars(d, l, f, maxw)]
        if len(wrapped) * lh <= maxh: return f, lh, wrapped
    raise ValueError(f"the output does not fit its panel even wrapped at {lo} px ({len(lines)} lines): show fewer lines")

def _text_panel(d, x0, y0, pw, ph, lines, S, label, color):
    d.rounded_rectangle([x0, y0, x0 + pw, y0 + ph], radius=14 * S, fill="#0c0f13", outline=PAL["line"], width=max(1, int(S)))
    d.text((x0 + 22 * S, y0 + 12 * S), label, font=font(14 * S, True), fill=PAL["red"] if label == "ERROR" else PAL["green"])
    top = y0 + 44 * S; room = ph - 70 * S
    lines = [l if len(l) < 400 else l[:397] + "..." for l in lines] or [""]
    f, lh, lines = fit_wrapped(d, lines, pw - 44 * S, room)
    y = top
    for l in lines: d.text((x0 + 22 * S, y), l, font=f, fill=color); y += lh

def slide_png(spec, W, H, S, state, path, bg="gradient"):
    S_GLOBAL[0] = S
    im = background(W, H, S, bg); d = Draw(im)
    k = spec["kind"]; n = state + 1
    if k == "title":
        d.rectangle([0, 0, 14 * S, H], fill=PAL["accent"])
        d.text((110 * S, H * 0.36), spec["title"], font=font(58 * S, True), fill=PAL["text"])
        if spec["subtitle"]:
            f = font(24 * S); y = H * 0.36 + 100 * S
            for l in wrap(spec["subtitle"], f, W - 260 * S, d): d.text((110 * S, y), l, font=f, fill=PAL["muted"]); y += 38 * S
    elif k == "bullets":
        _title(d, spec, W, S); f = font(28 * S); y = 250 * S
        for i, b in enumerate(spec["bullets"][:n]):
            d.ellipse([100 * S, y + 10 * S, 114 * S, y + 24 * S], fill=PAL["accent"])
            for l in wrap(b, f, W - 330 * S, d): d.text((140 * S, y), l, font=f, fill=PAL["text"]); y += 44 * S
            y += 20 * S
    elif k == "compare":
        _title(d, spec, W, S)
        for si, side in enumerate((spec["left"], spec["right"])):
            if not side or si >= n: continue
            x0 = (90 + si * 710) * S; w = 640 * S; y0 = 230 * S
            d.rounded_rectangle([x0, y0, x0 + w, y0 + 560 * S], radius=16 * S, fill=PAL["surface"], outline=PAL["line"], width=max(1, int(S)))
            d.text((x0 + 34 * S, y0 + 28 * S), side[0], font=font(30 * S, True), fill=PAL["accent"] if si == 0 else PAL["green"])
            y = y0 + 100 * S
            for line in side[1:]:
                for l in wrap(line, font(24 * S), w - 90 * S, d): d.text((x0 + 56 * S, y), l, font=font(24 * S), fill=PAL["text"]); y += 38 * S
                d.ellipse([x0 + 34 * S, y - 28 * S, x0 + 44 * S, y - 18 * S], fill=PAL["muted"]); y += 14 * S
    elif k == "diagram":
        _title(d, spec, W, S)
        f = font(24 * S, True); fl = font(15 * S); shown = 0; rows = spec["flows"]; rh = 140 * S
        y = (330 if len(rows) == 1 else 260) * S
        for row in rows:
            widths = [max(200 * S, d.textlength(t, font=f) + 56 * S) for t, _ in row]
            gap = 90 * S; total = sum(widths) + gap * (len(row) - 1)
            if total > W - 160 * S: gap = max(50 * S, (W - 160 * S - sum(widths)) / max(1, len(row) - 1)); total = sum(widths) + gap * (len(row) - 1)
            x = (W - total) / 2
            for i, ((t, lab), w) in enumerate(zip(row, widths)):
                shown += 1
                if shown > n: break
                if i > 0:
                    d.line([(x - gap + 8 * S, y + 40 * S), (x - 14 * S, y + 40 * S)], fill=PAL["accent"], width=int(4 * S))
                    d.polygon([(x - 6 * S, y + 40 * S), (x - 22 * S, y + 28 * S), (x - 22 * S, y + 52 * S)], fill=PAL["accent"])
                    if lab: d.text((x - gap / 2, y + 22 * S), lab, font=fl, fill=PAL["muted"], anchor="md")
                d.rounded_rectangle([x, y, x + w, y + 80 * S], radius=14 * S, fill=PAL["surface"], outline=PAL["accent"], width=int(2 * S))
                d.text((x + w / 2, y + 40 * S), t, font=f, fill=PAL["text"], anchor="mm"); x += w + gap
            y += rh
    elif k == "code" and spec["code2"]:
        _title(d, spec, W, S, y=44)
        y0 = (170 if spec["title"] else 90) * S; avail = H - y0 - (110 if spec.get("caption") else 70) * S; gap = 30 * S
        total = W - 140 * S; pw1 = (total - gap) * 0.5; pw2 = total - gap - pw1
        ph = avail * (0.64 if spec["output"] else 1.0)
        fits = [fit_font(d, ["00 " + l for l in c2], w - 50 * S, ph - 68 * S, 30, 11, lh=1.5 if len(c2) <= 14 else 1.28)[0].size for c2, w in ((spec["code"], pw1), (spec["code2"], pw2))]
        fs = int(min(fits) / S)                                   # both panels use the same font size
        _code_panel(d, 70 * S, y0, pw1, ph, spec["code"], spec["lang"], list(spec["hl"]), len(spec["code"]), S, label=spec.get("label") or "CRAW", fontsize=fs)
        if n >= 2: _code_panel(d, 70 * S + pw1 + gap, y0, pw2, ph, spec["code2"], spec.get("lang2", "rust"), [], len(spec["code2"]), S, label=spec.get("label2") or "RUST", fontsize=fs)
        if n >= 3 and spec["output"]:
            oy = y0 + ph + 24 * S
            _text_panel(d, 70 * S, oy, total, avail - ph - 24 * S, spec["output"], S, "OUTPUT (both programs print this)", PAL["text"])
    elif k == "code":
        _title(d, spec, W, S, y=44)
        code = spec["code"]; plan = stage_plan(spec); vis, hl, show_out = plan[min(state, len(plan) - 1)]
        has_out = bool(spec["output"]); x0, y0 = 70 * S, (170 if spec["title"] else 90) * S
        avail = H - y0 - (110 if spec.get("caption") else 70) * S
        f0, _ = fit_font(d, ["00 " + l for l in code], 10 ** 6, avail - 70 * S, 34, 11)
        longest = max([d.textlength("00 " + l, font=f0) for l in code] + [0]) + 70 * S
        pw = min(max(longest, 460 * S), W * 0.60 if has_out else W - 140 * S)
        ow = W - (x0 + pw + 30 * S) - 70 * S
        need = panel_need(d, code, pw - 50 * S, avail - 10 * S, 34)
        if has_out: need = max(need, int(44 * S + len(spec["output"]) * 24 * 1.5 * S * 0.8 + 30 * S) if False else need)
        ph = min(avail, max(need, 200 * S)); y0 += max(0, avail - ph) * 0.3
        _code_panel(d, x0, y0, pw, ph, code, spec["lang"], hl, vis, S, fontsize=34)
        if has_out and show_out:
            ox = x0 + pw + 30 * S
            _text_panel(d, ox, y0, ow, ph, spec["output"], S, "ERROR" if spec.get("expect") else "OUTPUT", PAL["red"] if spec.get("expect") else PAL["text"])
    elif k == "rust":
        _title(d, spec, W, S, y=44)
        y0 = (170 if spec["title"] else 90) * S; ph = H - y0 - (110 if spec.get("caption") else 70) * S; gap = 30 * S
        pw = (W - 140 * S - gap) / 2
        _code_panel(d, 70 * S, y0, pw, ph, spec["code"], "craw", [], len(spec["code"]), S, label="CRAW")
        if n >= 2: _code_panel(d, 70 * S + pw + gap, y0, pw, ph, spec["rust"] or [""], "rust", [], len(spec["rust"] or [""]), S, label="RUST (craw transpile)", numbers=False, fontsize=20)
    elif k == "table":
        _title(d, spec, W, S, y=44)
        cols, rows = spec["cols"], spec["rows"]; show = rows if spec["reveal"] != "rows" else rows[:state + 1]
        x0, y0 = 70 * S, (170 if spec["title"] else 90) * S; tw = W - 140 * S; th = H - y0 - (100 if spec.get("caption") else 60) * S
        cells = [cols] + rows
        # fit one font size to the widest content
        sz = 30
        while sz >= 11:
            fm = font(sz * S, mono=True); fp = font(sz * S)
            widths = [max(d.textlength(str(r[c]) if c < len(r) else "", font=(fm if cols[c].lower() in MONO_COLS else fp)) for r in cells) + 40 * S for c in range(len(cols))]
            rh = sz * 2.1 * S
            if sum(widths) <= tw and rh * (len(rows) + 1) <= th: break
            sz -= 1
        else: raise ValueError(f"the table does not fit a slide ({len(rows)} rows): split it")
        scale = min(1.0, tw / sum(widths)); widths = [w * scale for w in widths] if scale < 1 else [w + (tw - sum(widths)) * (w / sum(widths)) for w in widths]
        y0 += max(0, th - rh * (len(rows) + 1)) * 0.3
        d.rounded_rectangle([x0, y0, x0 + tw, y0 + rh * (len(rows) + 1) + 8 * S], radius=12 * S, fill=PAL["surface"], outline=PAL["line"], width=max(1, int(S)))
        y = y0; x = x0
        for c, w in enumerate(widths): d.text((x + 20 * S, y + rh / 2), cols[c], font=font(sz * S, True), fill=PAL["accent"], anchor="lm"); x += w
        d.line([(x0 + 10 * S, y + rh), (x0 + tw - 10 * S, y + rh)], fill=PAL["line"], width=max(1, int(S)))
        y += rh
        for ri, r in enumerate(rows):
            if r not in show: y += rh; continue
            x = x0
            if ri % 2: d.rectangle([x0 + 4 * S, y, x0 + tw - 4 * S, y + rh], fill="#1a212b")
            for c, w in enumerate(widths):
                txt = r[c] if c < len(r) else ""; mono = cols[c].lower() in MONO_COLS
                col = PAL["green"] if cols[c].lower() == "result" else (PAL["warm"] if cols[c].lower() in ("symbol", "operator") else PAL["text"])
                d.text((x + 20 * S, y + rh / 2), txt, font=(fm if mono else fp), fill=col, anchor="lm"); x += w
            y += rh
    elif k == "steps":
        _title(d, spec, W, S, y=44)
        steps = spec["steps"]; x0, y0 = 70 * S, (175 if spec["title"] else 90) * S; room = H - y0 - 70 * S
        sz = 34
        while sz >= 12:
            fm = font(sz * S, mono=True); fn = font(int(sz * 0.62 * S)); rh = sz * 2.9 * S
            wmax = max(d.textlength((s[0] + ("   =>   " + s[2] if len(s) > 2 and s[2] else "")), font=fm) for s in steps) + 130 * S
            if wmax <= W - 140 * S and rh * len(steps) <= room: break
            sz -= 1
        else: raise ValueError("the steps do not fit a slide: split it")
        y0 += max(0, room - rh * len(steps)) * 0.3; y = y0
        for i, s in enumerate(steps[:n]):
            d.ellipse([x0, y + 4 * S, x0 + sz * 1.5 * S, y + 4 * S + sz * 1.5 * S], fill=PAL["accent"])
            d.text((x0 + sz * 0.75 * S, y + 4 * S + sz * 0.75 * S), str(i + 1), font=font(sz * S, True), fill="#0b1118", anchor="mm")
            tx = x0 + sz * 2.2 * S
            d.text((tx, y + 6 * S), s[0], font=fm, fill=PAL["text"])
            if len(s) > 2 and s[2]:
                ex = tx + d.textlength(s[0] + "   ", font=fm)
                d.text((ex, y + 6 * S), "=>  " + s[2], font=fm, fill=PAL["green"])
            if len(s) > 1 and s[1]: d.text((tx, y + sz * 1.55 * S), s[1], font=fn, fill=PAL["muted"])
            y += rh
    elif k == "image":
        _title(d, spec, W, S, y=44)
        src = Image.open(spec["file"]).convert("RGB"); y0 = (170 if spec["title"] else 70) * S
        aw, ah = W - 140 * S, H - y0 - (100 if spec.get("caption") else 50) * S
        sc = min(aw / src.width, ah / src.height); nw, nh = int(src.width * sc), int(src.height * sc)
        src = src.resize((nw, nh), Image.LANCZOS); x0 = (W - nw) // 2
        d.rounded_rectangle([x0 - 8 * S, y0 - 8 * S, x0 + nw + 8 * S, y0 + nh + 8 * S], radius=10 * S, outline=PAL["line"], width=max(1, int(S)), fill=PAL["surface"])
        im.paste(src, (x0, int(y0)))
    if spec.get("caption"):
        d.text((90 * S, H - 60 * S), spec["caption"], font=font(18 * S), fill=PAL["muted"])
    im.save(path)

# ---------------------------------------------------------------------------------------------------- cards
def progress_strip(d, W, H, S, n, total):
    if total <= 1: return
    gap = 6 * S; w = min(40 * S, (W - 2 * 110 * S - gap * (total - 1)) / total); x = 110 * S; y = H - 90 * S
    for i in range(total):
        d.rounded_rectangle([x, y, x + w, y + 6 * S], radius=3 * S, fill=PAL["accent"] if i + 1 == n else (PAL["line"] if i + 1 > n else "#2e6aa8"))
        x += w + gap

def card_png(W, H, S, series_title, line1, line2, line3, path, n=0, total=0, bg="gradient"):
    """Chapter title card (S = 1 when drawn at the output size); with a chapter n of N progress strip."""
    im = background(W, H, max(1, S), bg); d = Draw(im)
    d.rectangle([0, 0, 14 * S, H], fill=PAL["accent"])
    x = 110 * S
    d.text((x, H * 0.27), series_title, font=font(24 * S, True), fill=PAL["accent"])
    if n: d.text((x, H * 0.27 + 40 * S), f"Chapter {n} of {total}" if total else f"Chapter {n}", font=font(20 * S), fill=PAL["muted"])
    d.text((x, H * 0.40), line1, font=font(54 * S, True), fill=PAL["text"])
    if line2:
        f = font(23 * S); y = H * 0.40 + 92 * S
        for l in wrap(line2, f, W - x - 120 * S, d): d.text((x, y), l, font=f, fill="#c8d0da"); y += 36 * S
    if line3:
        f = font(20 * S); y = H * 0.40 + 190 * S
        for l in wrap(line3, f, W - x - 120 * S, d): d.text((x, y), l, font=f, fill=PAL["muted"]); y += 32 * S
    progress_strip(d, W, H, S, n, total)
    im.save(path)

def end_card_png(W, H, S, series_title, next_title, n, total, path, bg="gradient"):
    im = background(W, H, max(1, S), bg); d = Draw(im)
    d.rectangle([0, 0, 14 * S, H], fill=PAL["accent"]); x = 110 * S
    d.text((x, H * 0.33), series_title, font=font(24 * S, True), fill=PAL["accent"])
    if next_title:
        d.text((x, H * 0.43), "Next", font=font(22 * S), fill=PAL["muted"])
        d.text((x, H * 0.43 + 40 * S), next_title, font=font(48 * S, True), fill=PAL["text"])
    else:
        d.text((x, H * 0.43), "End of the series so far", font=font(40 * S, True), fill=PAL["text"])
    progress_strip(d, W, H, S, n, total)
    im.save(path)
