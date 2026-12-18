#!/usr/bin/env python3
"""Makes Gallery.crawform from the Skia / Material Gallery form every language shares
(crates/forge-kit/templates/skia-gallery/Gallery.rfm), with the converter of the Android gallery.
Run from the repository root: python crates/forge-lang-craw/templates/skia_gallery/make_crawform.py"""
import sys
from pathlib import Path

root = Path("crates")
sys.path.insert(0, str(root / "forge-lang-craw/templates/android_gallery"))
import rfm_to_crawform as c  # noqa: E402


def indent_of(line):
    return len(line) - len(line.lstrip(" "))


def block_end(lines, i):
    """The line after the object that starts at lines[i]: the first later line indented no deeper than it."""
    return next((j for j in range(i + 1, len(lines)) if lines[j].strip() and indent_of(lines[j]) <= indent_of(lines[i])), len(lines))


def prop(lines, a, b, name):
    """Index of `name = ...` among the own properties of the object lines[a:b] (not its children's), or None."""
    pad = " " * (indent_of(lines[a]) + 4)
    return next((j for j in range(a + 1, b) if lines[j].startswith(pad + name + " = ")), None)


def bump(lines, j, delta):
    key, value = lines[j].split(" = ")
    lines[j] = f"{key} = {int(value) + delta}"


def widen(lines, a, delta):
    """What an anchored control does when its parent grows by delta: `left,right` stretches it, `right` alone moves
    it, and what stretched passes the growth on to its own children."""
    b = block_end(lines, a)
    anchors = lines[prop(lines, a, b, "anchors")].split('"')[1].split(",") if prop(lines, a, b, "anchors") else []
    if "right" not in anchors:
        return
    key = "width" if "left" in anchors else "left"
    bump(lines, prop(lines, a, b, key), delta)
    if key == "width":
        for k in children(lines, a, b):
            widen(lines, k, delta)


def children(lines, a, b):
    return [j for j in range(a + 1, b) if lines[j].lstrip().startswith("object ") and indent_of(lines[j]) == indent_of(lines[a]) + 4]


def fit_stage(text):
    """The sections are designed 360 wide (an Android dp number) but sit in a stage as wide as the form (411): each
    one takes the stage's width, and its anchored controls grow with it, so the 16 margins on both sides stay equal."""
    lines = text.split("\n")
    stage = next(i for i, l in enumerate(lines) if l.endswith(": ScrollBox"))
    stage_end = block_end(lines, stage)
    width = int(lines[prop(lines, stage, stage_end, "width")].split(" = ")[1])
    for a in children(lines, stage, stage_end):
        wi = prop(lines, a, block_end(lines, a), "width")
        delta = width - int(lines[wi].split(" = ")[1])
        bump(lines, wi, delta)
        for k in children(lines, a, block_end(lines, a)):
            widen(lines, k, delta)
    return "\n".join(lines)

text = c.convert((root / "forge-kit/templates/skia-gallery/Gallery.rfm").read_text(encoding="utf-8"))
for rfm, craw in [("FilledButtonClick", "filled_button_click"), ("DarkSwitchChange", "dark_switch_change"), ("NavSelect", "nav_select")]:
    text = text.replace(f" = {rfm}\n", f" = {craw}\n")
# A window cannot be made too small for the layout: main.craw's keep_min_size clamps the form (a form has no constraints property in Craw).
text = text.replace('    position = "screen_center"\n', '    position = "screen_center"\n    on Resize = keep_min_size\n', 1)
# The bars dock by their `align` line below; the converter's default one before it is redundant here.
for cls, side in [("MdAppBar", "top"), ("MdNavBar", "bottom")]:
    text = text.replace(f": {cls}\n        align = \"{side}\"\n", f": {cls}\n")
(root / "forge-lang-craw/templates/skia_gallery/main.crawform").write_text(fit_stage(text), encoding="utf-8", newline="\n")
