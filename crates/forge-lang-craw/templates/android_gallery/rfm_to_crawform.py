#!/usr/bin/env python3
"""Turns the Rust Android gallery's designed forms (samples/android/gallery/forms/*.rfm) into .crawform files.

    python rfm_to_crawform.py <forms dir> <output dir>

The .rfm files name CCL's classes and properties (Pascal case, `alTop`, `[akLeft, akTop]`, `'text'`); a .crawform
has Craw's: the same classes, snake_case properties, `"top"`, `"left,top"`, `"text"`.  A form is
`<Name>Page`/`ShellForm`; the output file is `<Name>.crawform` (Shell, Material, Modern, Classic, Data, Dialogs, All).
Properties Craw's `ui` classes do not have are listed in DROP (checked by loading every form headlessly).
Run it again after the designer changes a form; the .crawform files are generated, not hand-written.
"""
import re
import sys
from pathlib import Path

# CCL properties with no Craw counterpart (or that the shell sets in code).
DROP = {"StyleName", "BevelInner", "BorderStyle", "BorderWidth", "Attached", "Variant.Dummy"}
# Classes the C library registers under another name, and classes Craw cannot create.
ALIAS = {"GroupHeader": "DividerBevel", "RollOut": "CategoryPanel"}
SKIP_CLASSES = {"ErrorControl"}
AUTO_ALIGN = {"MdAppBar": "top", "MdNavBar": "bottom"}
RENAME = {"ClientWidth": "width", "ClientHeight": "height", "SimpleText": "text"}
BOOLS = {"True": "True", "False": "False"}


def snake(name: str) -> str:
    s = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "_", name)
    return s.lower()


def enum_text(ident: str) -> str:
    m = re.match(r"^([a-z]+)([A-Z].*)$", ident)
    body = m.group(2) if m else ident
    return snake(body)


def value(v: str) -> str:
    v = v.strip()
    if v.startswith("'"):
        parts = re.findall(r"'((?:[^']|'')*)'", v)
        return '"' + "".join(p.replace("''", "'") for p in parts).replace("\\", "\\\\").replace('"', '\\"') + '"'
    if v.startswith("["):
        items = [i.strip() for i in v.strip("[]").split(",") if i.strip()]
        return '"' + ",".join(enum_text(i) for i in items) + '"'
    if v in BOOLS:
        return BOOLS[v]
    if re.fullmatch(r"-?\d+(\.\d+)?", v):
        return v
    if re.fullmatch(r"\$[0-9A-Fa-f]{6,8}", v):
        # A Delphi TColor, $00BBGGRR: Craw reads "#RRGGBB".
        b, g, r = v[-6:-4], v[-4:-2], v[-2:]
        return '"#' + (r + g + b).upper() + '"'
    if re.match(r"^cl[A-Z]", v):
        return '"' + snake(v[2:]) + '"'
    return '"' + enum_text(v) + '"'


def drop_stepper(text: str) -> str:
    """Craw's Stepper cannot be given steps (they are a collection; the class only links a wizard), so it would draw an
    empty band: its row (the label above it and the control, 112 dp) goes, the controls after it in its section and
    the sections after that move up, and the section is that much shorter."""
    row_height = 112  # the label (32) and the control (80)
    lines = text.splitlines(keepends=True)
    starts = [i for i, l in enumerate(lines) if l.startswith("    object ")]
    if not starts:
        return text

    def up(line: str, indent: int, by: int) -> str:
        m = re.match(r"^( {%d}(?:top|height) = )(\d+)$" % indent, line.rstrip("\n"))
        return line if not m else m.group(1) + str(int(m.group(2)) - by) + "\n"

    out = lines[: starts[0]]
    moved = 0  # how far the sections after the Stepper's move up
    for a, b in zip(starts, starts[1:] + [len(lines)]):
        block = lines[a:b]
        kids = [k for k, l in enumerate(block) if l.startswith("        object ")]
        stepper = next((n for n, k in enumerate(kids) if block[k].rstrip().endswith(": Stepper")), None)
        if stepper is None:
            if moved:
                block = [up(l, 8, moved) if l.lstrip().startswith("top = ") else l for l in block[:6]] + block[6:]
            out.extend(block)
            continue
        ends = kids[1:] + [len(block)]
        head = [up(l, 8, row_height) if l.lstrip().startswith("height = ") else l for l in block[: kids[0]]]
        out.extend(head)
        for n, (k, e) in enumerate(zip(kids, ends)):
            if n in (stepper - 1, stepper):
                continue
            obj = block[k:e]
            if n > stepper:
                done = False
                for t, l in enumerate(obj):
                    if not done and re.match(r"^ {12}top = \d+$", l.rstrip("\n")):
                        obj[t], done = up(l, 12, row_height), True
            out.extend(obj)
        moved = row_height
    return "".join(out)


def drop_rows(text: str, classes) -> str:
    """Controls Craw's classes cannot fill (they draw nothing without their items, or draw broken): each one and the
    label above it go, the rows below move up into the gap, the section is that much shorter, and the sections after
    it move up too."""
    lines = text.splitlines(keepends=True)
    starts = [i for i, l in enumerate(lines) if l.startswith("    object ")]
    if not starts:
        return text

    def num(block, key, indent):
        m = re.search(r"^ {%d}%s = (-?\d+)$" % (indent, key), "".join(block), re.M)
        return int(m.group(1)) if m else None

    def add(block, key, indent, by, first=True):
        out, done = [], False
        for l in block:
            m = re.match(r"^( {%d}%s = )(-?\d+)$" % (indent, key), l.rstrip("\n"))
            if m and not (done and first):
                l, done = m.group(1) + str(int(m.group(2)) + by) + "\n", True
            out.append(l)
        return out

    out = lines[: starts[0]]
    moved = 0
    for a, b in zip(starts, starts[1:] + [len(lines)]):
        block = lines[a:b]
        kids = [k for k, l in enumerate(block) if l.startswith("        object ")]
        ends = kids[1:] + [len(block)]
        objs = [block[k:e] for k, e in zip(kids, ends)]
        head = block[: kids[0]]
        if moved:
            head = add(head, "top", 8, -moved) if num(head, "top", 8) is not None else head
        gone = 0
        keep = []
        i = 0
        while i < len(objs):
            nxt = objs[i + 1] if i + 1 < len(objs) else None
            cls = objs[i + 1][0].split(": ")[-1].strip() if nxt else None
            if nxt and cls in classes:
                label_top = num(objs[i], "top", 12) or 0
                after = objs[i + 2] if i + 2 < len(objs) else None
                if after is not None:
                    delta = (num(after, "top", 12) or 0) - label_top
                else:
                    delta = (num(head, "height", 8) or 0) - gone - label_top - 4
                    delta = max(delta, 0)
                gone += delta
                i += 2
                # everything after the pair moves up by the gap
                for j in range(i, len(objs)):
                    objs[j] = add(objs[j], "top", 12, -delta)
                continue
            keep.append(objs[i])
            i += 1
        if gone:
            head = add(head, "height", 8, -gone)
        out.extend(head)
        for o in keep:
            out.extend(o)
        moved += gone
    return "".join(out)


# Craw's classes that dock by default (CCL's do not, so a saved form leaves `Align` out): on a page of sections they
# would fill the section and cover its other controls.
DOCKS = {"StatusBar", "ToolBar", "Splitter", "HeaderControl", "SplitView", "Card", "TabBar", "TabSet", "PageListTreeView", "ButtonPanel"}
COLLECTIONS = {"Items", "Steps", "Tabs", "ItemsEx"}
CHIP_WIDTH = {"Design": 90, "Code": 74, "Removable": 111, "Filter": 90}
NOT_FILLED = set()  # classes whose rows are dropped (none: every class loads and draws; kept for a class that does not)


def fix_sizes(text: str) -> str:
    """What CCL sizes itself and a Craw form has to be told: an avatar group is as wide as its avatars overlap, a button
    panel stays where it is put (its default is to dock), and a button group's buttons fit in one row of the page."""
    lines = text.splitlines()
    out = []
    i = 0
    while i < len(lines):
        l = lines[i]
        m = re.match(r"^( *)object \w+: (AvatarGroup|ButtonPanel|ButtonGroup)\s*$", l)
        if not m:
            out.append(l)
            i += 1
            continue
        ind, cls = len(m.group(1)), m.group(2)
        j = i + 1
        while j < len(lines) and (not lines[j].strip() or len(lines[j]) - len(lines[j].lstrip()) > ind):
            j += 1
        block = lines[i:j]
        if cls == "AvatarGroup":
            n = 0
            for b_ in block:
                mm = re.match(r"^ *items = \[(.*)\]\s*$", b_)
                if mm:
                    n = mm.group(1).count('",') + 1
            block = [re.sub(r"^( *width = )\d+", lambda q: q.group(1) + str(36 + 24 * max(n - 1, 0)), b_) for b_ in block]
        elif cls == "ButtonGroup":
            block = [re.sub(r"^( *button_width = )\d+", lambda q: q.group(1) + "76", b_) for b_ in block]
        out.extend(block)
        i = j
    return "\n".join(out) + "\n"


# The Rust gallery re-flows the All page for a phone in code (samples/android/gallery/forms/All.rs, `arrange`): every
# control is undocked, gets the column's width, a height that suits its class and sits under its label; controls that
# mean nothing on their own are hidden.  A Craw form has no such pass (it does not know a class's default height), so
# the same result is written into the .crawform: the heights are what the Rust page measures for each class.
NOT_ON_A_PHONE = {"Card", "NavPanePage", "Page", "TabSheet", "WizardPage", "PairSplitterSide", "Splitter", "SplitView",
                  "PairSplitter", "EmbeddedFormPanel", "Image", "PaintBox", "ErrorControl", "HeatMap", "SkeletonPanel",
                  "PageListTreeView", "ToolButton", "SpeedButton"}
PHONE_HEIGHT = {
    "AvatarGroup": 36, "Bevel": 16, "ButtonGroup": 48, "ButtonPanel": 38, "CalcEdit": 24, "CaptionPanel": 110,
    "CardPanel": 90, "CategoryButtons": 200, "CategoryPanel": 160, "CategoryPanelGroup": 330, "CheckComboBox": 40,
    "CheckGroup": 130, "ChipGroup": 64, "ColorBox": 24, "ColorButton": 25, "ColorListBox": 160, "ComboBoxEx": 24,
    "ControlList": 130, "DateEdit": 24, "DirectoryEdit": 24, "DividerBevel": 24, "DrawGrid": 100, "EditButton": 24,
    "FileNameEdit": 24, "FloatSpinEdit": 24, "FlowPanel": 56, "Gantt": 160, "GridPanel": 130, "HeaderControl": 48,
    "HotKey": 24, "ImageListBox": 120, "LabeledEdit": 56, "ListFilterEdit": 24, "ListViewFilterEdit": 24,
    "MarkupLabel": 23, "NavigationPane": 220, "Notebook": 150, "PageList": 150, "Panel": 50, "RichEdit": 89,
    "ScrollBox": 150, "Shape": 96, "StackPanel": 130, "StatusBar": 28, "TabBar": 48, "TabControl": 130, "TabSet": 48,
    "TimeEdit": 24, "ToggleBox": 25, "ToolBar": 52, "TreeFilterEdit": 24, "UpDown": 31, "ValidateEdit": 24,
    "ValueListEditor": 150,
}
# What the Rust page flows with, where a control then sizes itself to less (an avatar group, a markup label).
FLOW_HEIGHT = {"AvatarGroup": 40, "MarkupLabel": 28}
GEOMETRY_LINE = re.compile(r"^ {12}(left|top|width|height|align) = ")


def arrange_phone(text: str) -> str:
    """Re-flows the sections of a page as the Rust gallery's `arrange` does: labels (22 high) and controls in one
    column at left 16, 6 dp from the top, a label and its control 28 dp apart, 16 dp between a control and the next
    label; hidden controls take their label with them (and a label left without its control goes too)."""
    lines = text.splitlines()
    sec_at = [i for i, l in enumerate(lines) if l.startswith("    object ")]
    out = lines[: sec_at[0]] if sec_at else lines
    for a, b in zip(sec_at, sec_at[1:] + [len(lines)]):
        block = lines[a:b]
        kid_at = [k for k, l in enumerate(block) if l.startswith("        object ")]
        if not kid_at:
            out.extend(block)
            continue
        head = block[: kid_at[0]]
        kids = [block[k:e] for k, e in zip(kid_at, kid_at[1:] + [len(block)])]

        def cls(kid):
            return kid[0].split(": ")[-1].strip()

        # (label, control) pairs: a label waits for its control; a hidden control takes its label with it, and a label
        # left without a control (its control was dropped by the conversion) goes too.
        shown = []
        label = None
        for kid in kids:
            c = cls(kid)
            if c == "MdText":
                label = kid
            elif c in NOT_ON_A_PHONE:
                label = None
            else:
                shown.append((label, kid))
                label = None
        y = 6
        body = []
        for lab, kid in shown:
            if lab is not None:
                body.append(place_kid(lab, y, 22))
                y += 28
            c = cls(kid)
            h = PHONE_HEIGHT.get(c)
            if h is None:
                m = next((re.match(r"^ {12}height = (\d+)$", l) for l in kid if re.match(r"^ {12}height = (\d+)$", l)), None)
                h = max(int(m.group(1)), 24) if m else 24
            if c == "LabeledEdit":
                y += 18
            body.append(place_kid(kid, y, h, grow=c not in ("AvatarGroup", "MarkupLabel")))
            y += FLOW_HEIGHT.get(c, h) + 16
        head = [l for l in head if not re.match(r"^ {8}height = ", l)]
        head.insert(1, f"        height = {max(y + 4, 1)}")
        out.extend(head)
        for k in body:
            out.extend(k)
    return chr(10).join(out) + chr(10)


def place_kid(kid, y, h, grow=True):
    """A control block with its own geometry replaced: left 16, top y, width 328 (an avatar group and a markup label
    keep the width they size themselves to), height h, undocked."""
    old_w = next((l for l in kid if re.match(r"^ {12}width = ", l)), None)
    body = [l for l in kid[1:] if not GEOMETRY_LINE.match(l)]
    geo = ["            left = 16", f"            top = {y}"]
    if grow or old_w is None:
        geo.append("            width = 328")
    else:
        geo.append(old_w)
    geo += [f"            height = {h}", '            align = "none"']
    if kid[0].rstrip().endswith(": TabBar"):
        # (the Rust page selects the first tab)
        body.append("            tab_index = 0")
    return [kid[0]] + geo + body



# Craw's `ui` has no clipboard: the Dialogs page's Copy and Paste buttons (Rust: `set_clipboard_text`, `clipboard_text`)
# are left out, and the file button moves up into their place.
NO_CLIPBOARD = ("DialogsDlgCopy", "DialogsDlgPaste")


def drop_clipboard(text: str) -> str:
    lines = text.splitlines()
    out, i, gone = [], 0, 0
    in_open = False
    while i < len(lines):
        l = lines[i]
        m = re.match(r"^        object (\w+): ", l)
        if m and m.group(1) in NO_CLIPBOARD:
            i += 1
            while i < len(lines) and not re.match(r"^ {0,8}object ", lines[i]):
                i += 1
            gone += 56
            continue
        if m:
            in_open = m.group(1) == "DialogsDlgOpen"
        if in_open and gone and re.match(r"^            top = \d+$", l):
            l = "            top = %d" % (int(l.split("=")[1]) - gone)
        out.append(l)
        i += 1
    # the section that held them is shorter by the two rows
    sec = False
    for k, l in enumerate(out):
        if l.startswith("    object "):
            sec = l.startswith("    object DialogsSection4:")
        elif sec and re.match(r"^        height = \d+$", l):
            out[k] = "        height = %d" % (int(l.split("=")[1]) - gone)
            break
    return (chr(10).join(out) + chr(10)).replace('caption = "Clipboard and files"', 'caption = "Files"')


def load_drops() -> set:
    """`Class.prop` lines of drops.txt: properties a Craw class does not have (found by loading the forms)."""
    f = Path(__file__).with_name("drops.txt")
    if not f.exists():
        return set()
    return {l.strip() for l in f.read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")}


def convert(text: str, prefix: str = "") -> str:
    drops = load_drops()
    classes = []
    out = []
    lines = text.splitlines()
    depth = 0
    skip = 0
    i = 0
    while i < len(lines):
        raw = lines[i].strip()
        i += 1
        if not raw:
            continue
        m = re.match(r"^object (\w+): (\w+)$", raw)
        if m:
            if skip:
                skip += 1
                continue
            if m.group(2) in SKIP_CLASSES:
                skip = 1
                continue
            oname = m.group(1) if (depth == 0 or not prefix) else prefix + m.group(1)
            out.append("    " * depth + f"object {oname}: {ALIAS.get(m.group(2), m.group(2))}")
            classes.append(ALIAS.get(m.group(2), m.group(2)))
            if m.group(2) == "MdCard":
                # CCL gives a card its face color only when its kind is set, and a saved form leaves the default out.
                out.append("    " * (depth + 1) + 'kind = "filled"')
            if m.group(2) in DOCKS and classes[:-1] and classes[-2] == "Panel":
                out.append("    " * (depth + 1) + 'align = "none"')
            if m.group(2) in AUTO_ALIGN:
                # A saved form leaves out what equals the default; the bars are meant to dock (a later `align` wins).
                out.append("    " * (depth + 1) + f'align = "{AUTO_ALIGN[m.group(2)]}"')
            depth += 1
            continue
        if raw == "end":
            if skip:
                skip -= 1
                continue
            depth -= 1
            classes.pop()
            continue
        if skip:
            continue
        m = re.match(r"^([\w.]+) = (.*)$", raw)
        if not m:
            continue
        name, val = m.groups()
        # A collection (Items = < item Caption = 'a' end ... >): the captions (or names) become a list of texts, for the
        # properties Craw's classes have as lists (`items`, `steps`); any other collection is skipped.
        if val == "<":
            texts = []
            seen = False
            while i < len(lines):
                l = lines[i].strip()
                i += 1
                m2 = re.match(r"^(Caption|Name|Title|Text) = (.*)$", l)
                if m2 and not seen:
                    texts.append(value(m2.group(2)))
                    seen = True
                if l == "end":
                    seen = False
                if l.endswith(">"):
                    break
            if name == "Items" and classes and classes[-1] == "Breadcrumb":
                # (a breadcrumb's items are one path: "Home/Projects/CCL")
                line = "    " * depth + 'path = "' + "/".join(t.strip('"') for t in texts) + '"'
                if not out or out[-1] != line:
                    out.append(line)
            elif name in COLLECTIONS and not (classes and f"{classes[-1]}.{snake(name)}" in drops):
                out.append("    " * depth + f"{'items' if name == 'ItemsEx' else snake(name)} = [{', '.join(texts)}]")
            continue
        # A list: Lines.Strings = ( 'a' 'b')
        if val == "(":
            items = []
            while i < len(lines):
                l = lines[i].strip()
                i += 1
                items.append(l.rstrip(")"))
                if l.endswith(")"):
                    break
            base = name.split(".")[0]
            vals = [value(x) for x in items if x]
            out.append("    " * depth + f"{snake(base)} = [{', '.join(vals)}]")
            continue
        if "." in name or name in DROP or (classes and f"{classes[-1]}.{snake(name)}" in drops):
            continue
        if name == "OnCreate":
            continue
        if len(name) > 2 and name.startswith("On") and name[2].isupper() and re.fullmatch(r"[A-Za-z_]\w*", val) and val not in BOOLS:
            out.append("    " * depth + f"on {name[2:]} = {val}")
            continue
        out.append("    " * depth + f"{RENAME.get(name, snake(name))} = {value(val)}")
        # A chip is as wide as its caption (CCL sizes it itself; a Craw form gives it a width).
        if name == "Caption" and classes and classes[-1] == "Chip":
            w = CHIP_WIDTH.get(val.strip("'"))
            if w:
                out.append("    " * depth + f"width = {w}")
    return "\n".join(out) + "\n"


INTEROP = """    object AllRustInterop: Panel
        left = 0
        top = {top}
        width = 360
        height = 300
        caption = ""
        bevel_outer = "none"
        object AllRustTitle: MdText
            left = 16
            top = 4
            width = 328
            height = 24
            anchors = "left,top,right"
            caption = "Rust interop"
            role = "label"
            secondary = True
        object AllRustCard: MdCard
            left = 16
            top = 36
            width = 328
            height = 248
            anchors = "left,top,right"
            kind = "outlined"
            object AllRustInlineHead: MdText
                left = 16
                top = 12
                width = 296
                height = 24
                anchors = "left,top,right"
                caption = "Inline Rust: a rust: block in main.craw"
                role = "title"
            object AllRustInline: MdText
                left = 16
                top = 40
                width = 296
                height = 40
                anchors = "left,top,right"
                caption = "..."
                secondary = True
            object AllRustFileHead: MdText
                left = 16
                top = 90
                width = 296
                height = 24
                anchors = "left,top,right"
                caption = "Functions of rust/helpers.rs"
                role = "title"
            object AllRustFile: MdText
                left = 16
                top = 118
                width = 296
                height = 48
                anchors = "left,top,right"
                caption = "..."
                secondary = True
            object AllRustMean: MdText
                left = 16
                top = 170
                width = 296
                height = 24
                anchors = "left,top,right"
                caption = "..."
                secondary = True
            object AllRustAgain: MdButton
                left = 16
                top = 202
                width = 296
                height = 44
                anchors = "left,top,right"
                caption = "Run the Rust again"
                icon_name = "refresh-cw"
                on Click = rust_again
"""


def interop_section(text: str) -> str:
    """The Rust interop section appended to the All page: below the last section."""
    bottom, top, height, inside = 0, 0, 0, False
    for line in text.splitlines():
        if line.startswith("    object "):
            bottom = max(bottom, top + height)
            top, height, inside = 0, 0, True
        elif inside and line.startswith("        top = "):
            top = int(line.split("=")[1])
        elif inside and line.startswith("        height = "):
            height = int(line.split("=")[1])
    bottom = max(bottom, top + height)
    return INTEROP.format(top=bottom + 8)



def main():
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    dst.mkdir(parents=True, exist_ok=True)
    for f in sorted(src.glob("*.rfm")):
        # Component names are unique in a running form and the pages share one: a page prefixes its own.
        text = convert(f.read_text(encoding="utf-8"), "" if f.stem == "Shell" else f.stem)
        if f.stem == "All":
            text = drop_rows(text, NOT_FILLED)
            text = fix_sizes(text)
            text = arrange_phone(text)
        if f.stem == "Dialogs":
            text = drop_clipboard(text)
        if f.stem == "Shell":
            # The navigation bar's handler (main.craw): the one thing the Rust form wires in code.
            text = re.sub(r'(\n( +)items = "[^"]*"\n)', lambda m: m.group(1) + m.group(2) + "on Select = nav_select\n", text, count=1)
            text = text.replace('actions = "moon"\n', 'actions = "moon"\n        on Action = app_bar_action\n', 1)
        if f.stem == "All":
            text += interop_section(text)
        (dst / (f.stem + ".crawform")).write_text(text, encoding="utf-8", newline="\n")
        print("wrote", f.stem + ".crawform")


if __name__ == "__main__":
    main()
