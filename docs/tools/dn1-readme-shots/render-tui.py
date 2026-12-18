# Renders a tmux pane (colors, reverse, underline) to a PNG, one cell = CW x CH pixels, DejaVu Sans Mono.
#   python3 render-tui.py <tmux-socket> <target> <out.png> <cols> <rows> [font-px cell-w cell-h]
import subprocess
import sys

import pyte
from PIL import Image, ImageDraw, ImageFont

sock, target, out = sys.argv[1], sys.argv[2], sys.argv[3]
cols, rows = int(sys.argv[4]), int(sys.argv[5])
fpx, cw, ch = (int(v) for v in (sys.argv[6:9] if len(sys.argv) > 8 else (13, 8, 17)))
raw = subprocess.run(['tmux', '-L', sock, 'capture-pane', '-p', '-e', '-t', target],
                     capture_output=True, text=True).stdout.rstrip('\n')
scr = pyte.Screen(cols, rows)
pyte.Stream(scr).feed(raw.replace('\n', '\r\n'))
font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf', fpx)
img = Image.new('RGB', (cols * cw, rows * ch), (0, 0, 0))
d = ImageDraw.Draw(img)
NAMES = {'black': '000000', 'red': 'cd3131', 'green': '0dbc79', 'brown': 'e5e510', 'blue': '2472c8',
         'magenta': 'bc3fbc', 'cyan': '11a8cd', 'white': 'e5e5e5'}


def color(c, default):
    hexv = NAMES.get(c, c)
    try:
        return tuple(int(hexv[i:i + 2], 16) for i in (0, 2, 4))
    except (ValueError, TypeError):
        return default


top = (ch - fpx) // 2 - 1
for y in range(rows):
    for x in range(cols):
        c = scr.buffer[y][x]
        fg, bg = color(c.fg, (204, 204, 204)), color(c.bg, (0, 0, 0))
        if c.reverse:
            fg, bg = bg, fg
        d.rectangle([x * cw, y * ch, x * cw + cw - 1, y * ch + ch - 1], fill=bg)
        if c.data.strip():
            d.text((x * cw, y * ch + top), c.data, font=font, fill=fg)
        if c.underscore:
            d.line([x * cw, y * ch + ch - 2, x * cw + cw - 1, y * ch + ch - 2], fill=fg)
img.save(out, optimize=True)
