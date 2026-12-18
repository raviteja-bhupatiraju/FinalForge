#!/usr/bin/env python3
"""Writes geometry.json: where every control of the Rust gallery really sits at run time, as the Craw forms need it.

    python rect_geometry.py <rects dir> <fanout-table.tsv> [font dir] [gallery_form.rfm] [geometry.json]

The Rust gallery (samples/gallery) is the source of truth.  Its pages were captured at run time with `--rects`, which
dumps the rectangle of every visible component (class, name, caption, x, y, w, h in device pixels of the whole window,
200% DPI) into <rects dir>/t<T>-p<P>/tab<T>-page<P>-rects.json; fanout-table.tsv lists tab, tab caption, page, page
caption and page object name of the 29 pages.  A .crawform needs left/top/width/height of every control relative to its
parent's client area (the designer does not run main.craw and applies no `align`), so this script turns the absolute
rectangles into those, subtracting the parent's rectangle and its client insets (a group box's frame and caption, a
scroll box's border, ...).  The BorderSpacing gaps of the rfm are inside the measured rectangles already.

* A page the dumps lack (the Bindings page: its capture could not select the page) is laid out here from the rfm with
  the VCL/LCL alignment rules (`layout_page`); on the pages that have a dump the same code reproduces it to within a
  pixel or two (printed as the "layout check").
* A label keeps its measured width, but at least what its caption needs in the window's own font (about 15% wider than
  Liberation Sans, which the captures show), and a label the handlers write into (dynamic text) reaches its parent's
  right edge: every page label is pinned (AutoSize off), so the form's size is the size it has.
* A label with WordWrap gets its caption as lines, and the height of its lines (the window's font is taller) (`lines`): Craw's Label has no word_wrap, and the designer draws a
  caption's line breaks only.  The lines are broken at the label's width with Liberation Sans (the font of the captures).
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import rfm_layout as rl  # noqa: E402

FRAME_TOP = 120          # the page area starts below the menu, tool bar, title band, search box and the category tabs
PAGE_HEIGHT = 553        # its height in the 960 x 700 window of the captures
CANVAS = (1150, 690)     # the page area of the Craw window (1180 x 860): the designer's page is this big, so that
                         # what the designer shows is what the window shows; the controls grow by their anchors
WIDE, NARROW = 954, 778  # a page's width without / with the strip of sub-page tabs on its left (176)
# The client area of a container, as the parent of its controls: (left, top) inside its own rectangle.
INSETS = {"GroupBox": (2, 18), "ScrollBox": (1, 1), "CategoryPanel": (1, 25), "CaptionPanel": (1, 22),
          "ControlList": (1, 1), "TabControl": (2, 26)}
# What a control's text takes: Liberation Sans, 9 pt = 12 px; the line height is 14 (12 for 8 pt, 21 for 14 pt bold).
FONT_PX, LINE = 12.0, 14
TEXT_LINE = 16  # a line of the window's own font (Noto Sans 9 pt on GTK), so that the lines of a wrapped label fit


def half(v):
    return round(v / 2)


def inset(node):
    if node.cls == "Panel":
        return (0, 0) if node.get("BevelOuter") == "bvNone" else (2, 2)
    return INSETS.get(node.cls, (0, 0))


def font_of(node, fonts):
    from PIL import ImageFont
    size = float(node.get("Font.Size") or 9)
    bold = "fsBold" in (node.get("Font.Style") or "")
    return ImageFont.truetype(str(fonts / ("LiberationSans-Bold.ttf" if bold else "LiberationSans-Regular.ttf")),
                              FONT_PX * size / 9), round(LINE * size / 9)


def wrap(text, width, font):
    """Greedy word wrap of text to width pixels: the lines."""
    lines, line = [], ""
    for word in text.split(" "):
        trial = word if not line else line + " " + word
        if line and font.getlength(trial) > width:
            lines.append(line)
            line = word
        else:
            line = trial
    return lines + [line]


def dynamic_labels():
    """The names of the labels handlers.craw writes a caption into."""
    code = (HERE / "handlers.craw").read_text(encoding="utf-8")
    return set(re.findall(r'(?:find\(|label_of\(\w+, )"(\w+)"\)\.caption', code))


def nodes(node):
    for kid in node.kids:
        yield kid
        yield from nodes(kid)


def find(node, name):
    return next((n for n in [node, *nodes(node)] if n.name == name), None)


def num(node, key, default=None):
    v = node.get(key)
    return int(v) if v is not None and re.fullmatch(r"-?\d+", v) else default


def layout_page(page, origin, size, fonts):
    """{name: (x, y, w, h)} in page pixels (absolute logical) for every control under `page`, by the VCL rules:
    alTop and alBottom stack in from the edges, alLeft and alRight from what is left, alClient fills the rest, the
    rest sits at Left/Top; BorderSpacing (left, top, right, bottom) is outside the control; a wrapped label is as
    tall as its lines."""
    out = {}

    def label_height(kid, width):
        font, line = font_of(kid, fonts)
        text = rl.text_of(kid.get("Caption"))
        n = len(wrap(text, width, font)) if kid.get("WordWrap") == "True" else 1
        return n * line

    def place(node, ox, oy, cw, ch):
        kids = [k for k in node.kids if k.get("Visible") != "False" and k.cls != "ToolBar"]
        left, top, right, bottom = 0, 0, cw, ch
        for al in ("alTop", "alBottom", "alLeft", "alRight", "alClient"):
            for kid in (k for k in kids if k.get("Align") == al):
                l, t, r, b = rl.spacing(kid) or (0, 0, 0, 0)
                w, h = num(kid, "Width", 0), num(kid, "Height", 0)
                if al in ("alTop", "alBottom") and kid.cls == "Label":
                    h = label_height(kid, right - left - l - r)
                if al == "alTop":
                    rect = (left + l, top + t, right - left - l - r, h)
                    top += t + h + b
                elif al == "alBottom":
                    rect = (left + l, bottom - b - h, right - left - l - r, h)
                    bottom -= t + h + b
                elif al == "alLeft":
                    rect = (left + l, top + t, w, bottom - top - t - b)
                    left += l + w + r
                elif al == "alRight":
                    rect = (right - r - w, top + t, w, bottom - top - t - b)
                    right -= l + w + r
                else:
                    rect = (left + l, top + t, right - left - l - r, bottom - top - t - b)
                finish(kid, ox, oy, rect)
        for kid in (k for k in kids if k.get("Align") in (None, "alNone")):
            w, h = num(kid, "Width"), num(kid, "Height")
            if num(kid, "Left") is None or w is None or h is None:
                continue
            finish(kid, ox, oy, (num(kid, "Left"), num(kid, "Top", 0), w, h))

    def finish(kid, ox, oy, rect):
        x, y, w, h = rect
        out[kid.name] = (ox + x, oy + y, w, h)
        if kid.cls not in ("Viewbox",):
            i = inset(kid)
            place(kid, ox + x + i[0], oy + y + i[1], w - 2 * i[0], h - i[1] - i[0])

    place(page, origin[0], origin[1], size[0], size[1])
    return out


def relative(page, absolute, origin):
    """{name: [x, y, w, h]} relative to each control's parent's client area, from absolute rectangles (the page's
    client area starts at `origin`)."""
    rel = {}

    def walk(parent, origin):
        for kid in parent.kids:
            r = absolute.get(kid.name)
            if r is None:
                continue
            rel[kid.name] = [r[0] - origin[0], r[1] - origin[1], r[2], r[3]]
            i = inset(kid)
            walk(kid, (r[0] + i[0], r[1] + i[1]))

    walk(page, origin)
    return rel


def stretch(page, rel, gx, gy):
    """The page grown by (gx, gy): every control moves and grows by its anchors (the alignment of the Rust form), and
    a container's controls by the container's growth; the controls of a layout panel stay as measured."""
    def walk(node, gx, gy):
        for kid in node.kids:
            if kid.name not in rel:
                continue
            x, y, w, h = rel[kid.name]
            kx = ky = 0
            if node.cls not in rl.LAYOUT_PARENTS and node.cls not in rl.OPAQUE_PARENTS:
                a = rl.anchors_of(kid)
                left, top, right, bottom = (k in a for k in ("left", "top", "right", "bottom"))
                x += gx if right and not left else 0
                w += gx if left and right else 0
                y += gy if bottom and not top else 0
                h += gy if top and bottom else 0
                kx, ky = (gx if left and right else 0), (gy if top and bottom else 0)
            rel[kid.name] = [x, y, w, h]
            walk(kid, kx, ky)
    walk(page, gx, gy)


def main():
    dumps, table = Path(sys.argv[1]), Path(sys.argv[2])
    fonts = Path(sys.argv[3]) if len(sys.argv) > 3 else Path("/usr/share/fonts/truetype/liberation")
    rfm = Path(sys.argv[4]) if len(sys.argv) > 4 else HERE.parents[3] / "samples/gallery/src/gallery_form.rfm"
    dst = Path(sys.argv[5]) if len(sys.argv) > 5 else HERE / "geometry.json"
    root = rl.parse_text(rfm.read_text(encoding="utf-8"))
    rows = [l.rstrip("\n").split("\t") for l in table.read_text(encoding="utf-8").splitlines() if l.strip()]
    per_tab = {}
    for r in rows:
        per_tab[r[0]] = per_tab.get(r[0], 0) + 1
    result = {}
    dynamic = dynamic_labels()
    for tab, _, page_no, _, page_name, *_ in rows:
        page = find(root, page_name)
        strip = per_tab[tab] > 1
        origin = (180 if strip else 4, FRAME_TOP)
        size = [NARROW if strip else WIDE, PAGE_HEIGHT]
        found = list(dumps.glob(f"t{tab}-p{page_no}/*rects.json"))
        laid = layout_page(page, origin, size, fonts)
        if found:
            absolute = {r["name"]: (half(r["x"]), half(r["y"]), half(r["w"]), half(r["h"]))
                        for r in json.load(open(found[0])) if r["x"] is not None}
            miss = [n for n in absolute if n in laid]
            worst = max((max(abs(a - b) for a, b in zip(absolute[n], laid[n])) for n in miss), default=0)
            exact = sum(all(abs(a - b) <= 2 for a, b in zip(absolute[n], laid[n])) for n in miss)
            print(f"layout check {page_name}: {exact}/{len(miss)} within 2 px, worst {worst}")
        else:
            absolute = laid
            print(f"{page_name}: no dump, laid out from the rfm ({len(laid)} controls)")
        rel = relative(page, absolute, origin)
        top = [rel[k.name] for k in page.kids if k.name in rel]
        canvas = (max(CANVAS[0], *(x + w for x, y, w, h in top)), max(CANVAS[1], *(y + h for x, y, w, h in top)))
        stretch(page, rel, canvas[0] - size[0], canvas[1] - size[1])
        controls = {}
        parents = {k.name: n for n in [page, *nodes(page)] for k in n.kids}
        for name, r in rel.items():
            kid = find(page, name)
            entry = {"r": r}
            if kid.cls == "Label":
                font, _ = font_of(kid, fonts)
                text = rl.text_of(kid.get("Caption")).replace("&", "")
                parent = parents[name]
                room_w, room_h = ((canvas[0], canvas[1]) if parent is page else
                                  (rel[parent.name][2] - 2 * inset(parent)[0],
                                   rel[parent.name][3] - inset(parent)[1] - inset(parent)[0]))
                n = 1
                if kid.get("WordWrap") == "True":
                    lines = wrap(rl.text_of(kid.get("Caption")), r[2] * 0.93, font)
                    if len(lines) > 1:
                        entry["lines"], n = lines, len(lines)
                elif "right" not in rl.anchors_of(kid):
                    need = -(-max((font.getlength(t) for t in text.split("\n")), default=0) * 1.15 // 1) + 4
                    if rl.snake(name) in dynamic:
                        need = max(need, room_w - r[0] - 8)
                    r[2] = int(max(r[2], min(need, room_w - r[0])))
                size = float(kid.get("Font.Size") or 9)
                r[3] = int(min(max(r[3], n * round(TEXT_LINE * size / 9)), room_h - r[1]))
            controls[name] = entry
        result[page_name] = {"size": list(canvas), "c": controls}
    dst.write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(len(result), "pages,", sum(len(p["c"]) for p in result.values()), "controls ->", dst)


main()
