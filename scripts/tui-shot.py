#!/usr/bin/env python3
"""Turns a terminal-widgetset snapshot (the JSON of `cargo run --example tui_snapshot --features tui`) into a PNG.

    scripts/tui-shot.py SNAPSHOT.json [OUT.png] [--font PATH] [--size PX] [--scale N]
    scripts/tui-shot.py DIR            (every *.json in DIR, next to it as *.png)

Each cell is drawn the way a terminal draws it: the background, then the glyph in the foreground color.  Block
elements (U+2580..U+259F) and box drawing (U+2500..U+257F) are drawn as rectangles and lines on the cell grid, not
from the font, so neighbors join without seams whatever the font's metrics; text comes from a monospace font
(JetBrains Mono Nerd Font Mono, else Noto Sans Mono, else whatever `fc-list` finds).  Attributes: bold and italic
pick the font faces, dim mixes the color halfway to the background, reverse swaps the colors, underline, strike and
curly underline are drawn as lines.
"""

import json
import os
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

BOLD, DIM, ITALIC, UNDERLINE, REVERSE, STRIKE, CURLY = 1, 2, 4, 8, 16, 32, 64

HOME = os.path.expanduser("~")
JB = os.path.join(HOME, ".local/share/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-{}.ttf")
NOTO = "/usr/share/fonts/noto/NotoSansMono-{}.ttf"


def find_fonts(explicit):
    """Regular, bold, italic and bold italic faces, and fallbacks for characters the first one lacks."""
    if explicit:
        return [explicit] * 4, []
    for pattern in (JB, NOTO):
        faces = [pattern.format(s) for s in ("Regular", "Bold", "Italic", "BoldItalic")]
        if os.path.exists(faces[0]):
            faces = [f if os.path.exists(f) else faces[0] for f in faces]
            fallbacks = [p for p in (NOTO.format("Regular"), "/usr/share/fonts/TTF/DejaVuSansMono.ttf", "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf", "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf") if os.path.exists(p) and p != faces[0]]
            return faces, fallbacks
    try:
        out = subprocess.run(["fc-list", ":spacing=mono", "file"], capture_output=True, text=True).stdout
        paths = sorted(line.split(":")[0] for line in out.splitlines() if line.strip().endswith((".ttf:", ".otf:")) or ".ttf" in line)
        regular = next((p for p in paths if "Regular" in p), paths[0])
        return [regular] * 4, []
    except Exception:
        sys.exit("no monospace font found: pass --font PATH")


class Cmap:
    """Which characters a font file has."""

    def __init__(self, path):
        self.chars = set()
        try:
            from fontTools.ttLib import TTFont

            self.chars = set(TTFont(path, fontNumber=0).getBestCmap().keys())
        except Exception:
            self.chars = None

    def has(self, ch):
        return self.chars is None or ord(ch) in self.chars


def rgb(v):
    return ((v >> 16) & 255, (v >> 8) & 255, v & 255)


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


# Box drawing: (up, down, left, right) weights, 1 light, 2 heavy, 3 double.
def box_lines(ch):
    o = ord(ch)
    table = {
        "─": (0, 0, 1, 1), "━": (0, 0, 2, 2), "│": (1, 1, 0, 0), "┃": (2, 2, 0, 0),
        "┌": (0, 1, 0, 1), "┐": (0, 1, 1, 0), "└": (1, 0, 0, 1), "┘": (1, 0, 1, 0),
        "├": (1, 1, 0, 1), "┤": (1, 1, 1, 0), "┬": (0, 1, 1, 1), "┴": (1, 0, 1, 1), "┼": (1, 1, 1, 1),
        "┏": (0, 2, 0, 2), "┓": (0, 2, 2, 0), "┗": (2, 0, 0, 2), "┛": (2, 0, 2, 0),
        "┣": (2, 2, 0, 2), "┫": (2, 2, 2, 0), "┳": (0, 2, 2, 2), "┻": (2, 0, 2, 2), "╋": (2, 2, 2, 2),
        "═": (0, 0, 3, 3), "║": (3, 3, 0, 0), "╔": (0, 3, 0, 3), "╗": (0, 3, 3, 0), "╚": (3, 0, 0, 3), "╝": (3, 0, 3, 0),
        "╠": (3, 3, 0, 3), "╣": (3, 3, 3, 0), "╦": (0, 3, 3, 3), "╩": (3, 0, 3, 3), "╬": (3, 3, 3, 3),
        "╴": (0, 0, 1, 0), "╵": (1, 0, 0, 0), "╶": (0, 0, 0, 1), "╷": (0, 1, 0, 0),
        "╸": (0, 0, 2, 0), "╹": (2, 0, 0, 0), "╺": (0, 0, 0, 2), "╻": (0, 2, 0, 0),
        "╭": (0, 1, 0, 1), "╮": (0, 1, 1, 0), "╰": (1, 0, 0, 1), "╯": (1, 0, 1, 0),
    }
    if ch in table:
        return table[ch]
    return None


def draw_box(d, x, y, w, h, ch, fg, lw):
    if ch in "╌┄┈":
        for i in range(4):
            d.rectangle([x + i * w / 4, y + h / 2 - lw / 2, x + i * w / 4 + w / 8, y + h / 2 + lw / 2 - 1], fill=fg)
        return True
    if ch in "╎┆┊":
        for i in range(4):
            d.rectangle([x + w / 2 - lw / 2, y + i * h / 4, x + w / 2 + lw / 2 - 1, y + i * h / 4 + h / 8], fill=fg)
        return True
    if ch in "┅┇":
        for i in range(3):
            if ch == "┅":
                d.rectangle([x + i * w / 3, y + h / 2 - lw, x + i * w / 3 + w / 5, y + h / 2 + lw - 1], fill=fg)
            else:
                d.rectangle([x + w / 2 - lw, y + i * h / 3, x + w / 2 + lw - 1, y + i * h / 3 + h / 5], fill=fg)
        return True
    lines = box_lines(ch)
    if lines is None:
        return False
    cx, cy = x + w // 2, y + h // 2
    rounded = ch in "╭╮╰╯"
    if rounded:
        # A quarter of an ellipse from the middle of one edge of the cell to the middle of the other.
        rx, ry = w - w // 2, h - h // 2
        centers = {"╭": (cx + rx, cy + ry, 180, 270), "╮": (cx - rx, cy + ry, 270, 360), "╰": (cx + rx, cy - ry, 90, 180), "╯": (cx - rx, cy - ry, 0, 90)}
        ex, ey, a0, a1 = centers[ch]
        d.arc([ex - rx, ey - ry, ex + rx, ey + ry], a0, a1, fill=fg, width=lw)
        return True
    u, dn, l, rt = lines

    def thick(k):
        return lw * 2 if k == 2 else lw

    def seg_v(y0, y1, k):
        if k == 3:
            for off in (-lw, lw):
                d.rectangle([cx + off - lw // 2, y0, cx + off - lw // 2 + lw - 1, y1], fill=fg)
        else:
            t = thick(k)
            d.rectangle([cx - t // 2, y0, cx - t // 2 + t - 1, y1], fill=fg)

    def seg_h(x0, x1, k):
        if k == 3:
            for off in (-lw, lw):
                d.rectangle([x0, cy + off - lw // 2, x1, cy + off - lw // 2 + lw - 1], fill=fg)
        else:
            t = thick(k)
            d.rectangle([x0, cy - t // 2, x1, cy - t // 2 + t - 1], fill=fg)

    ext = lw  # Lines meet in the middle with a little overlap.
    if u:
        seg_v(y, cy + (ext if (l or rt) else 0), u)
    if dn:
        seg_v(cy - (ext if (l or rt) else 0), y + h - 1, dn)
    if l:
        seg_h(x, cx + (ext if (u or dn) else 0), l)
    if rt:
        seg_h(cx - (ext if (u or dn) else 0), x + w - 1, rt)
    return True


def draw_block(d, x, y, w, h, ch, fg, bg):
    """Block elements as rectangles of the cell."""
    o = ord(ch)
    if o == 0x2580:  # upper half
        d.rectangle([x, y, x + w - 1, y + h // 2 - 1], fill=fg)
    elif 0x2581 <= o <= 0x2588:  # lower eighths .. full
        k = o - 0x2580
        top = y + h - round(h * k / 8)
        d.rectangle([x, top, x + w - 1, y + h - 1], fill=fg)
    elif 0x2589 <= o <= 0x258F:  # left seven eighths .. one eighth
        k = 0x2590 - o
        d.rectangle([x, y, x + round(w * k / 8) - 1, y + h - 1], fill=fg)
    elif o == 0x2590:  # right half
        d.rectangle([x + w // 2, y, x + w - 1, y + h - 1], fill=fg)
    elif o in (0x2591, 0x2592, 0x2593):
        d.rectangle([x, y, x + w - 1, y + h - 1], fill=mix(bg, fg, {0x2591: 0.25, 0x2592: 0.5, 0x2593: 0.75}[o]))
    elif o == 0x2594:  # upper one eighth
        d.rectangle([x, y, x + w - 1, y + max(1, round(h / 8)) - 1], fill=fg)
    elif o == 0x2595:  # right one eighth
        d.rectangle([x + w - max(1, round(w / 8)), y, x + w - 1, y + h - 1], fill=fg)
    elif 0x2596 <= o <= 0x259F:  # quadrants: upper left, upper right, lower left, lower right
        quads = {0x2596: "3", 0x2597: "4", 0x2598: "1", 0x2599: "134", 0x259A: "14", 0x259B: "123", 0x259C: "124", 0x259D: "2", 0x259E: "23", 0x259F: "234"}[o]
        hw, hh = w // 2, h // 2
        for q in quads:
            qx = x if q in "13" else x + hw
            qy = y if q in "12" else y + hh
            d.rectangle([qx, qy, qx + (hw if q in "13" else w - hw) - 1, qy + (hh if q in "12" else h - hh) - 1], fill=fg)
    else:
        return False
    return True


def render(path, out, font_path=None, size=16, scale=1):
    snap = json.load(open(path, encoding="utf-8"))
    cols, rows, cells = snap["cols"], snap["rows"], snap["cells"]
    size *= scale
    faces, fallbacks = find_fonts(font_path)
    fonts = [ImageFont.truetype(f, size) for f in faces]
    cmap = Cmap(faces[0])
    fb = [(ImageFont.truetype(f, size), Cmap(f)) for f in fallbacks]
    cw = round(fonts[0].getlength("M"))
    ch_ = round(size * 1.3)
    asc, desc = fonts[0].getmetrics()
    base = (ch_ - (asc + desc)) // 2
    lw = max(1, round(size / 14))
    img = Image.new("RGB", (cols * cw, rows * ch_), (0, 0, 0))
    d = ImageDraw.Draw(img)
    for i, (code, fgv, bgv, attrs, width) in enumerate(cells):
        if width == 0:
            continue
        cx, cy = (i % cols) * cw, (i // cols) * ch_
        fg, bg = rgb(fgv), rgb(bgv)
        if attrs & REVERSE:
            fg, bg = bg, fg
        if attrs & DIM:
            fg = mix(fg, bg, 0.45)
        w = cw * max(1, width)
        d.rectangle([cx, cy, cx + w - 1, cy + ch_ - 1], fill=bg)
        ch = chr(code)
        if ch != " ":
            if not (draw_block(d, cx, cy, w, ch_, ch, fg, bg) or draw_box(d, cx, cy, w, ch_, ch, fg, lw)):
                face = fonts[(1 if attrs & BOLD else 0) + (2 if attrs & ITALIC else 0)]
                if not cmap.has(ch):
                    face = next((f for f, m in fb if m.chars is not None and m.has(ch)), face)
                # Glyphs centered in their cell(s) (a wide one in two).
                gw = face.getlength(ch)
                d.text((cx + (w - gw) / 2, cy + base), ch, font=face, fill=fg)
        if attrs & UNDERLINE:
            d.rectangle([cx, cy + ch_ - 2 * lw - 1, cx + w - 1, cy + ch_ - lw - 1], fill=fg)
        if attrs & STRIKE:
            d.rectangle([cx, cy + ch_ // 2, cx + w - 1, cy + ch_ // 2 + lw - 1], fill=fg)
        if attrs & CURLY:
            pts = [(cx + k, cy + ch_ - 3 * lw + (lw if (k // max(1, cw // 4)) % 2 else 0)) for k in range(w)]
            d.line(pts, fill=(220, 60, 60), width=lw)
    img.save(out)
    return out


def main():
    args = sys.argv[1:]
    opt = lambda n, default=None: args[args.index(n) + 1] if n in args else default
    font, size, scale = opt("--font"), int(opt("--size", "16")), int(opt("--scale", "1"))
    plain = [a for i, a in enumerate(args) if not a.startswith("--") and (i == 0 or args[i - 1] not in ("--font", "--size", "--scale"))]
    if not plain:
        sys.exit(__doc__)
    src = plain[0]
    if os.path.isdir(src):
        for f in sorted(os.listdir(src)):
            if f.endswith(".json"):
                print(render(os.path.join(src, f), os.path.join(src, f[:-5] + ".png"), font, size, scale))
    else:
        out = plain[1] if len(plain) > 1 else os.path.splitext(src)[0] + ".png"
        print(render(src, out, font, size, scale))


if __name__ == "__main__":
    main()
