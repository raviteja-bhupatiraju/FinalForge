"""Builds crates/forge-core/templates/skia-gallery/Gallery.rfm from the designed pages of the Rust gallery
(samples/android/gallery/forms/*.rfm): one form, `Form1`, with an app bar, a navigation bar and a scrolling
stage that holds the sections of the Material, Modern, Classic, Data and Dialogs pages (names prefixed per
page).  Handlers: FilledButtonClick, DarkSwitchChange, NavSelect.  Run from the repository root:
python scripts/skia-gallery/make_gallery.py"""
import re

BASE = 'samples/android/gallery/forms/'
PAGES = [('Material', 'M'), ('Modern', 'Mo'), ('Classic', 'C'), ('Data', 'D'), ('Dialogs', 'Dl')]
SHELL = """object Form1: Form
  Left = 200
  Top = 120
  Caption = 'Skia / Material Gallery'
  StyleName = 'Material Light'
  ClientWidth = 411
  ClientHeight = 740
  Position = poScreenCenter
  object AppBar: MdAppBar
    Left = 0
    Top = 0
    Width = 411
    Height = 64
    Align = alTop
    Caption = 'Material'
    NavIcon = 'layers'
    Actions = 'moon'
  end
  object Nav: MdNavBar
    Left = 0
    Top = 660
    Width = 411
    Height = 80
    Align = alBottom
    Items = 'palette:Material|sparkles:Modern|layout-grid:Classic|chart-bar:Data|layers:Dialogs'
    OnSelect = NavSelect
  end
  object Stage: ScrollBox
    Left = 0
    Top = 64
    Width = 411
    Height = 596
    Align = alClient
    BorderStyle = bsNone
"""

out = []
y = 0
for name, pre in PAGES:
    t = open(BASE + name + '.rfm', encoding='utf-8').read().replace('\r\n', '\n')
    h = int(re.search(r'^  ClientHeight = (\d+)', t, re.M).group(1))
    lines = t.split('\n')
    i = next(k for k, l in enumerate(lines) if l.startswith('  object '))
    body = lines[i:]
    while body and body[-1] == '':
        body.pop()
    assert body[-1] == 'end'
    body.pop()
    names = set(re.findall(r'object (\w+):', t))
    in_section = False
    for l in body:
        if l.startswith('  object '):
            in_section = True
        m = re.match(r'^(\s*)object (\w+): (\w+)$', l)
        if m:
            l = f"{m.group(1)}object {pre}{m.group(2)}: {m.group(3)}"
        m = re.match(r'^(\s*)(\w+) = (\w+)$', l)
        if m and m.group(3) in names:  # a reference to another component (Attached = Button)
            l = f"{m.group(1)}{m.group(2)} = {pre}{m.group(3)}"
        if l.startswith('    Top = '):
            l = f"    Top = {int(l.split('=')[1]) + y}"
        if l.startswith('    Width = 360'):
            l = '    Width = 360\n    Anchors = [akLeft, akTop, akRight]'
        out.append('  ' + l.replace('\n', '\n  '))
    y += h

text = SHELL + '\n'.join(out) + '\n  end\nend\n'
text = text.replace('object MMdButton100201: MdButton', 'object FilledButton: MdButton', 1)
text = text.replace("          IconName = 'plus'\n", "          IconName = 'plus'\n          OnClick = FilledButtonClick\n", 1)
text = text.replace('object MDarkSwitch: MdSwitch', 'object DarkSwitch: MdSwitch', 1)
i = text.index('object DarkSwitch')
j = text.index("          Caption = 'Dark theme'\n", i)
text = text[:j] + '          OnChange = DarkSwitchChange\n' + text[j:]
open('crates/forge-core/templates/skia-gallery/Gallery.rfm', 'w', encoding='utf-8', newline='\n').write(text)
print(y, len(text))
