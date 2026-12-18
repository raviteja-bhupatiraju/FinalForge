"""Draws Final Forge's icon: a hammer striking an anvil, on a copper tile.

One geometry (a 256 grid) feeds both outputs, so the SVG and the ICO agree:

    python assets/make_forge_icon.py crates/final-forge/assets
      -> final-forge.svg, final-forge.ico, final-forge-{16,32,48,256}.png
"""
import math, os, sys
from PIL import Image, ImageDraw

TOP, BOTTOM = (232, 110, 52), (150, 44, 18)
STEEL, STEEL_DARK, SPARK = (244, 238, 232), (214, 200, 188), (255, 208, 96)
HEAD, HEAD_LIGHT, WOOD = (62, 54, 56), (112, 102, 104), (226, 176, 114)
RADIUS, PAD = 52, 8

DY = 14  # the anvil sits lower to leave room for the hammer
ANVIL = [(x, y + DY) for x, y in [
    (34, 84), (62, 84), (62, 78), (206, 78), (206, 110), (150, 110), (150, 130),
    (176, 150), (176, 176), (200, 176), (200, 196), (56, 196), (56, 176), (80, 176),
    (80, 150), (106, 130), (106, 110), (62, 110), (62, 104), (34, 90)]]
FACE = [(x, y + DY) for x, y in [(62, 78), (206, 78), (206, 90), (62, 90)]]

# The hammer in mid-strike: the head's lower corner meets the anvil face at IMPACT.
IMPACT, THETA = (118, 78 + DY), math.radians(38)
H = (math.cos(THETA), -math.sin(THETA))   # handle direction (up and to the right)
A = (math.sin(THETA), math.cos(THETA))    # head's long axis
HL, HT, HANDLE_LEN, HANDLE_W = 28, 13, 72, 11


def _pt(c, a, s, b, t):
    return (c[0] + a[0] * s + b[0] * t, c[1] + a[1] * s + b[1] * t)


# Head center so that its lowest corner (+HL along A, -HT along H) lands on IMPACT.
_corner = _pt((0, 0), A, HL, H, -HT)
C = (IMPACT[0] - _corner[0], IMPACT[1] - _corner[1])
HAMMER_HEAD = [_pt(C, A, s, H, t) for s, t in ((-HL, -HT), (HL, -HT), (HL, HT), (-HL, HT))]
HAMMER_HANDLE = [_pt(C, H, s, A, t) for s, t in ((0, -HANDLE_W / 2), (HANDLE_LEN, -HANDLE_W / 2),
                                                 (HANDLE_LEN, HANDLE_W / 2), (0, HANDLE_W / 2))]
# A highlight strip along the head's upper edge.
HEAD_SHINE = [_pt(C, A, s, H, t) for s, t in ((-HL + 4, HT - 5), (HL - 4, HT - 5), (HL - 4, HT - 2), (-HL + 4, HT - 2))]
# Sparks at the impact: (cx, cy, r).
SPARKS = [(IMPACT[0] - 30, IMPACT[1] - 10, 5), (IMPACT[0] - 44, IMPACT[1] - 26, 4),
          (IMPACT[0] + 22, IMPACT[1] - 12, 5), (IMPACT[0] + 36, IMPACT[1] - 2, 4), (IMPACT[0] - 14, IMPACT[1] - 24, 3)]


def svg():
    pts = lambda p: " ".join("%.1f,%.1f" % q for q in p)
    sparks = "".join('<circle cx="%.1f" cy="%.1f" r="%d" fill="rgb%s"/>' % (x, y, r, SPARK) for x, y, r in SPARKS)
    poly = lambda p, c: '<polygon points="%s" fill="rgb%s"/>' % (pts(p), c)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">'
        '<title>Final Forge</title>'
        '<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="rgb%s"/><stop offset="1" stop-color="rgb%s"/></linearGradient></defs>'
        '<rect x="%d" y="%d" width="%d" height="%d" rx="%d" fill="url(#g)"/>'
        '%s%s%s%s%s%s</svg>\n'
    ) % (TOP, BOTTOM, PAD, PAD, 256 - 2 * PAD, 256 - 2 * PAD, RADIUS,
         poly(ANVIL, STEEL), poly(FACE, STEEL_DARK), poly(HAMMER_HANDLE, WOOD),
         poly(HAMMER_HEAD, HEAD), poly(HEAD_SHINE, HEAD_LIGHT), sparks)


def render(size):
    S = 8
    W = size * S
    u = W / 256.0
    pad = (PAD if size >= 32 else 4) * u
    grad = Image.new("RGBA", (W, W))
    gd = ImageDraw.Draw(grad)
    for y in range(W):
        t = y / (W - 1)
        gd.line([(0, y), (W, y)], fill=tuple(int(round(TOP[i] + (BOTTOM[i] - TOP[i]) * t)) for i in range(3)) + (255,))
    mask = Image.new("L", (W, W), 0)
    ImageDraw.Draw(mask).rounded_rectangle([pad, pad, W - pad, W - pad], radius=RADIUS * u, fill=255)
    img = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    sc = lambda p: [(x * u, y * u) for x, y in p]
    d.polygon(sc(ANVIL), fill=STEEL + (255,))
    if size >= 32:
        d.polygon(sc(FACE), fill=STEEL_DARK + (255,))
    d.polygon(sc(HAMMER_HANDLE), fill=WOOD + (255,))
    d.polygon(sc(HAMMER_HEAD), fill=HEAD + (255,))
    if size >= 32:
        d.polygon(sc(HEAD_SHINE), fill=HEAD_LIGHT + (255,))
        for x, y, r in SPARKS:
            d.ellipse([(x - r) * u, (y - r) * u, (x + r) * u, (y + r) * u], fill=SPARK + (255,))
    return img.resize((size, size), Image.LANCZOS)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    open(os.path.join(out, "final-forge.svg"), "w", encoding="utf-8").write(svg())
    for s in (16, 32, 48, 256):
        render(s).save(os.path.join(out, "final-forge-%d.png" % s))
    render(256).save(os.path.join(out, "final-forge.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main()
