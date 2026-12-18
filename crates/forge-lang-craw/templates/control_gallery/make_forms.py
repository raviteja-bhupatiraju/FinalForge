#!/usr/bin/env python3
"""Makes the Craw Control Gallery's files from the Rust gallery's form (samples/gallery/src/gallery_form.rfm):
Shell.crawform (the tool bar, the title band, the status line and the category and sub-page tabs, the non-visual
components of the form), one <Page>.crawform per sub-page (the sub-page's controls) and main.craw (the tables the
forms need, handlers.craw, a status-line handler for every other event, and the window's load).
The controls are converted with the converter of the Android gallery (templates/android_gallery/rfm_to_crawform.py),
after rfm_layout.py has rewritten what Craw's `ui` classes cannot say: fonts and brush colors (dotted names), the
BorderSpacing gaps, actions, the properties Craw's classes lack (set on the live controls through CCL's own names).

    python make_forms.py [gallery_form.rfm] [output dir]

Run it from the repository root after the gallery's form or handlers.craw changes; the files it writes are generated,
not edited.  The drops.txt beside it lists the properties and events that Craw's classes do not have (found with
craw-lsp); handlers.craw is the hand-written part (the data the Rust gallery makes in form_create, and its handlers).
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE.parent / "android_gallery"))
sys.path.insert(0, str(HERE))
import rfm_to_crawform as conv  # noqa: E402
import rfm_layout as layout  # noqa: E402


def own_drops():
    """`Class.prop` and `Class.on_event` lines of drops.txt beside this script: what the desktop widgetset's Craw
    classes do not have (found by loading the forms with craw-lsp)."""
    f = HERE / "drops.txt"
    if not f.exists():
        return set()
    return {l.strip() for l in f.read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")}


conv.load_drops = own_drops
layout.DROPS = own_drops()
layout.GEOMETRY = json.loads((HERE / "geometry.json").read_text(encoding="utf-8"))  # rect_geometry.py writes it
# Standard actions (EditCut, FileOpen, ...) and command actions: CCL's action classes, which Craw's ui does not have;
# the controls they drive keep their handlers.
conv.SKIP_CLASSES = conv.SKIP_CLASSES | {
    "EditCut", "EditCopy", "EditPaste", "EditSelectAll", "EditUndo", "EditRedo", "EditDelete",
    "ListControlSelectAll", "ListControlCopySelection", "ListControlDeleteSelection", "PreviousTab", "NextTab",
    "FileOpen", "FileSaveAs", "SearchFind", "SearchFindNext", "SearchReplace", "ColorSelect", "BrowseURL",
    "FileExit", "CommandAction",
}

# The dotted properties Craw's classes have as one name (Font.Size is font_size, Brush.Color is brush_color ...).
FLAT = {"Font.Size": "FontSize", "Font.Name": "FontName", "Font.Color": "FontColor", "Brush.Color": "BrushColor",
        "Pen.Color": "PenColor", "EditLabel.Caption": "LabelCaption"}
DOTTED = re.compile(r"^( *)(%s) = (.*)$" % "|".join(re.escape(k) for k in FLAT))
FONT_STYLE = re.compile(r"^( *)Font\.Style = \[(.*)\]$")
FONT_FLAGS = {"fsBold": "FontBold", "fsItalic": "FontItalic", "fsUnderline": "FontUnderline"}


def lift_font(line):
    """`Font.Size = 14` is `FontSize = 14` for the converter (Craw's controls have font_size, font_color, font_bold and
    so on; the converter leaves out every dotted property), and `Font.Style = [fsBold]` becomes `FontBold = True`."""
    m = DOTTED.match(line)
    if m:
        return f"{m.group(1)}{FLAT[m.group(2)]} = {m.group(3)}"
    m = FONT_STYLE.match(line)
    if m:
        flags = [FONT_FLAGS[f.strip()] for f in m.group(2).split(",") if f.strip() in FONT_FLAGS]
        return "\n".join(f"{m.group(1)}{f} = True" for f in flags)
    return line


def lift_fonts(text):
    return "\n".join(lift_font(l) for l in text.splitlines()) + "\n"


PASCAL_PART = re.compile(r"'((?:[^']|'')*)'|#(\d+)")
CHAR_NAMES = {9: "\\t", 10: "\\n"}


def pascal_text(v):
    """The text of a Pascal string literal (`'a'#9'b'`): the quoted parts and the character codes, as a Craw string.
    A list's items (a ListView's columns, a tree's levels) are separated by tabs; `#1'Expanded'` is the tree's state
    mark, which Craw's strings cannot hold (there is no \\x01), so the tree is expanded in code."""
    out, skip_next = [], False
    for m in PASCAL_PART.finditer(v):
        if m.group(2) is not None:
            code = int(m.group(2))
            skip_next = code == 1
            out.append(CHAR_NAMES.get(code, ""))
        elif skip_next:
            skip_next = False
        else:
            out.append(m.group(1).replace("''", "'").replace("\\", "\\\\").replace('"', '\\"'))
    return '"' + "".join(out) + '"'


_value = conv.value


def value(v):
    """The converter's `value`, with character codes in a string literal read."""
    return pascal_text(v) if re.search(r"'#\d|^#\d", v.strip()) else _value(v)


conv.value = value
conv_convert = conv.convert
conv.convert = lambda text, *a: conv_convert(lift_fonts(layout.lifted(text)), *a)

OBJECT = re.compile(r"^( *)object (\w+): (\w+)\s*$")
CAPTION = re.compile(r"^( *)Caption = '((?:[^']|'')*)'\s*$")


def indent_of(line):
    return len(line) - len(line.lstrip())


def block_end(lines, start):
    """Index of the `end` line that closes the object at `start` (the same indent)."""
    ind = indent_of(lines[start])
    return next(i for i in range(start + 1, len(lines))
                if lines[i].strip() == "end" and indent_of(lines[i]) == ind)


def children(lines, start, end, ind):
    """(start, end, name, class) of the objects directly inside lines[start:end], at indent `ind`."""
    kids, i = [], start + 1
    while i < end:
        m = OBJECT.match(lines[i])
        if m and len(m.group(1)) == ind:
            e = block_end(lines, i)
            kids.append((i, e, m.group(2), m.group(3)))
            i = e + 1
        else:
            i += 1
    return kids


def caption(lines, start, end, ind):
    for l in lines[start + 1:end]:
        m = CAPTION.match(l)
        if m and len(m.group(1)) == ind:
            return m.group(2).replace("''", "'")
    return ""


def tab_sheets(lines):
    """[(category name, category caption, [(page name, page caption, start, end)])] in the Pages control's order."""
    pages = next(i for i, l in enumerate(lines) if l == "  object Pages: PageControl")
    result = []
    for cs, ce, cname, ccls in children(lines, pages, block_end(lines, pages), 4):
        if ccls != "TabSheet":
            continue
        subs = []
        for ss, se, _, scls in children(lines, cs, ce, 6):
            if scls != "PageControl":
                continue
            for ps, pe, pname, pcls in children(lines, ss, se, 8):
                if pcls == "TabSheet":
                    subs.append((pname, caption(lines, ps, pe, 10), ps, pe))
        result.append((cname, caption(lines, cs, ce, 6), subs))
    return result


def page_form(lines, name, cap, start, end):
    """The page as a Form: the converted TabSheet's controls (the sheet itself is the form).  The names are the Rust
    form's own, unique in it, so the page keeps them."""
    body = conv.convert("\n".join(lines[start:end + 1]) + "\n").splitlines()[1:]
    body = [l for l in body if not re.match(r"^    (visible|tab_order|caption) = ", l)]
    width, height = layout.GEOMETRY[name]["size"]
    head = [f"object {name}: Form", f'    caption = "{cap}"', f"    width = {width}", f"    height = {height}"]
    return "\n".join(head + body) + "\n"


def top_objects(lines):
    """[(name, class, start, end)] of the form's own children (indent 2), in the file's order."""
    found = []
    i = 0
    while i < len(lines):
        m = re.match(r"^  object (\w+): (\w+)\s*$", lines[i])
        if m:
            e = block_end(lines, i)
            found.append((m.group(1), m.group(2), i, e))
            i = e + 1
        else:
            i += 1
    return found


def shell_form(lines, tabs):
    """The shell: the form's own components (the tool bar, the title band, the non-visual ones) and the category and
    sub-page tabs, whose contents are the pages' forms.  The status line is a label the handlers write into."""
    out = ["object ShellForm: Form", '    caption = "CCL Component Gallery"', "    width = 1180", "    height = 860"]
    for name, cls, start, end in top_objects(lines):
        if name == "Pages":
            out += pages_block(tabs)
        elif name == "StatusBar1":
            out += ["    object status_text: Label", '        align = "bottom"', "        height = 24", '        caption = ""']
        else:
            out += ["    " + l for l in conv.convert("\n".join(lines[start:end + 1]) + "\n").splitlines()]
    return "\n".join(out) + "\n"


def pages_block(tabs):
    out = ["    object pages: PageControl", '        align = "client"']
    for k, (cname, ccap, subs) in enumerate(tabs):
        out += [f"        object {conv.snake(cname)}: TabSheet", f'            caption = "{ccap}"',
                f"            object sub_pages{k}: PageControl", '                align = "client"']
        for pname, pcap, _, _ in subs:
            out += [f"                object {conv.snake(pname)}: TabSheet", f'                    caption = "{pcap}"']
    return out


# The events with more than the sender, as CCL's event declarations give them (craw/formClasses).
EXTRA_PARAMS = {
    "link_label1_link_click": ["link", "index"], "button_group1_button_clicked": ["index"],
    "button_panel1_button_click": ["button"], "category_buttons1_button_clicked": ["category", "index"],
    "header_control1_section_click": ["section", "width"], "caption_panel1_button_click": ["button"],
    "control_list1_before_draw_item": ["index"], "orders_heat_map_cell_click": ["row", "col", "value"],
    "release_plan_task_change": ["index", "start", "finish"], "calc_edit1_accept_value": ["value"],
    "check_combo_box1_item_change": ["index"], "check_list_box1_click_check": ["index"],
    "media_player1_error": ["message"], "chip2_close": ["index"], "stepper1_step_click": ["index"],
    "breadcrumb1_item_click": ["index"], "check_group1_item_click": ["index"],
    "log_view1_record_dbl_click": ["row", "source", "message"], "web_view1_message": ["message"],
}
MAIN_HEAD = """# The Craw Control Gallery: every control of the CCL Component Gallery (samples/gallery), as designed forms for the
# default desktop widgetset (the native window).  Shell.crawform is the window: the tool bar, the title band, the
# category tabs (Basics, Inputs, Lists and Grids, ...) with a tab per page, and the status line.  Each page is its own
# form (<Page>.crawform, the page's controls); `place` puts a page's controls into its tab.
# The handlers are the gallery's events: the ones that matter on screen do what the Rust gallery's do (handlers.craw),
# every other one writes what happened into the status line.  A rust: block writes the data files of the data pages
# and a function gives the clock, so the program needs the Rust toolchain.
#
# Written by make_forms.py from samples/gallery/src/gallery_form.rfm and handlers.craw: running it again replaces this
# file.
import ui


def say(sender, what):
    sender.form().find("status_text").caption = sender.name + ": " + what


LABELS = []  # (label, width, height) as the forms place them


def note_labels(control):
    for child in control.children:
        if child._ccl() == "Label":
            LABELS.append((child, child.width, child.height))
        note_labels(child)


def pin_labels():
    # CCL's AutoSize (on by default, Craw's Label has no property for it) sizes a label to its text when the window is
    # shown: every label gets AutoSize off and the width and height its form gave it back.
    for label, width, height in LABELS:
        ui_native("set", label._id, "AutoSize", False)
        label.width = width
        label.height = height


def place(shell, name, page):
    note_labels(page)
    box = ui.ScrollBox()
    box.align = "client"
    shell.find(name).add_child(box)
    for control in [c for c in page.children]:
        box.add_child(control)
"""


SPACING_CODE = """

def apply_spacings(shell):
    # The forms place every control of a page; what is left here is what Craw's classes cannot say: CCL's own properties
    # (CCL_PROPS) and, for the few controls the forms do not place, the gaps of their border_spacing (SPACINGS), set on
    # the live controls.
    pin_labels()
    for name, prop, value in CCL_PROPS:
        ui_native("set", shell.find(name)._id, prop, value)
    for name, left, top, right, bottom in SPACINGS:
        control = shell.find(name)
        ui_native("set", control._id, "BorderSpacing.Left", left)
        ui_native("set", control._id, "BorderSpacing.Top", top)
        ui_native("set", control._id, "BorderSpacing.Right", right)
        ui_native("set", control._id, "BorderSpacing.Bottom", bottom)
        align = control.align
        control.align = "none"  # CCL lays the parent out again when the alignment changes
        control.align = align
"""

# The keys whose value names another component (the Rust form's `DataSource = PeopleSource` and so on).
REF_KEYS = {
    "active_card", "active_page", "app_storage", "associate", "binding_source", "compare_to_control", "connection",
    "control_to_validate", "data_set", "data_source", "error_indicator", "filtered_listbox", "filtered_listview",
    "filtered_treeview", "images", "list_source", "page_list", "popup_menu", "print_dialog", "selected_object",
    "source", "target", "validation_summary",
}
OBJECT_LINE = re.compile(r"^( *)object (\w+): (\w+)")
REF_LINE = re.compile(r'^ +(\w+) = "(\w+)"$')


def objects_of(text):
    return {m.group(2) for m in map(OBJECT_LINE.match, text.splitlines()) if m}


def snake_objects(text):
    """The components' names in snake case, as the references name them (the converter writes a reference as the
    snake case of the component's name)."""
    return "\n".join(OBJECT_LINE.sub(lambda m: f"{m.group(1)}object {conv.snake(m.group(2))}: {m.group(3)}", l)
                      for l in text.splitlines()) + "\n"


def cross_references(texts):
    """Takes the references to components of another form out of their forms: [(form, owner, key, target)].  The
    window sets them once it is loaded (`window`), when every component is in one tree."""
    names = set().union(*(objects_of(t) for t in texts.values()))
    wires = []
    for fname, text in texts.items():
        own, owner, keep = objects_of(text), None, []
        for line in text.splitlines(keepends=True):
            m = OBJECT_LINE.match(line)
            if m:
                owner = m.group(2)
            r = REF_LINE.match(line.rstrip("\n"))
            if r and r.group(1) in REF_KEYS and r.group(2) in names and r.group(2) not in own:
                wires.append((fname, owner, r.group(1), r.group(2)))
                continue
            keep.append(line)
        texts[fname] = "".join(keep)
    return wires


def window(pages, wires):
    """The window's load, at the top level: every form by its own literal name (the handlers the forms name are the
    program's functions above, and the compiler finds them for a literal name), each page's controls placed in its
    tab, then the references between the forms."""
    out = ['shell = ui.load_form("Shell.crawform")']
    out += [f'place(shell, "{conv.snake(p)}", ui.load_form("{p}.crawform"))' for p in pages]
    if wires:
        out += ["", "# The components a page's control uses from the window (a data source, an image list, a popup menu)."]
        out += [f'shell.find("{conv.snake(o)}").{k} = shell.find("{conv.snake(t)}")' for _, o, k, t in wires]
    return "\n\n\n" + "\n".join(out) + "\nbefore_show(shell)\nshell.show()\nafter_show(shell)\nui.run(shell)\n"


def handler_defs(text, defined):
    """One function per event handler the forms name: it writes the event into the status line."""
    names = []
    for m in re.finditer(r"^ *on \w+ = (\w+)$", text, re.M):
        if m.group(1) not in names and m.group(1) not in defined:
            names.append(m.group(1))
    defs = []
    for h in names:
        params = ", ".join(["sender"] + EXTRA_PARAMS.get(h, []))
        defs.append(f"def {h}({params}):\n    say(sender, \"{h}\")")
    return "\n\n" + "\n\n\n".join(defs)


def spacing_table():
    """SPACINGS as the Craw table the program applies: (control, left, top, right, bottom)."""
    rows = [f'    ("{conv.snake(name)}", {l}, {t}, {r}, {b}),' for name, (l, t, r, b) in layout.SPACINGS]
    return "SPACINGS = [\n" + "\n".join(rows) + "\n]\n"


def patch_table():
    rows = [f'    ("{conv.snake(name)}", "{prop}", {value}),' for name, prop, value in layout.PATCHES]
    return "CCL_PROPS = [\n" + "\n".join(rows) + "\n]\n"


def tables(tabs, texts):
    """The tables of handlers.craw: the list views' columns, the trees to expand, and for the search box the page of
    each component class (a page's own label lists its classes)."""
    columns = [f'    ("{conv.snake(n)}", {cols!r}),' for n, cols in layout.COLUMNS]
    expanded = [f'"{conv.snake(n)}"' for n in layout.EXPANDED]
    find, category = [], []
    for k, (_, _, subs) in enumerate(tabs):
        for pname, _, _, _ in subs:
            classes = re.search(r'object %s: Label\n(?: {12,}\S.*\n)*? {12}caption = "([^"]*)"' % conv.snake(pname + "Classes"),
                                texts[f"{pname}.crawform"])
            find.append(f'    ("{conv.snake(pname)}", "{classes.group(1) if classes else ""}"),')
            category.append(f'"{conv.snake(pname)}": {k}')
    return (patch_table() + "COLUMNS = [\n" + "\n".join(columns).replace("'", '"') + "\n]\n"
            f"EXPANDED = [{', '.join(expanded)}]\n"
            "FIND_TABLE = [\n" + "\n".join(find) + "\n]\n"
            "PAGE_CATEGORY = {" + ", ".join(category) + "}\n")


def own_handlers():
    """handlers.craw: the program's own functions, written by hand, and the names of those that are event handlers."""
    text = (HERE / "handlers.craw").read_text(encoding="utf-8")
    return text, set(re.findall(r"^def (\w+)\(", text, re.M))


def write_main(dst, pages, wires, forms_text, tabs, texts):
    own, defined = own_handlers()
    text = (MAIN_HEAD + spacing_table() + "\n" + tables(tabs, texts) + SPACING_CODE + own
            + handler_defs(forms_text, defined) + window(pages, wires))
    (dst / "main.craw").write_text(text, encoding="utf-8", newline="\n")


def main():
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "samples/gallery/src/gallery_form.rfm"
    dst = Path(sys.argv[2]) if len(sys.argv) > 2 else HERE
    lines = src.read_text(encoding="utf-8").splitlines()
    layout.read_actions("\n".join(lines))
    tabs = tab_sheets(lines)
    pages = [(pname, pcap, ps, pe) for _, _, subs in tabs for pname, pcap, ps, pe in subs]
    texts = {"Shell.crawform": shell_form(lines, tabs)}
    for pname, pcap, ps, pe in pages:
        texts[f"{pname}.crawform"] = page_form(lines, pname, pcap, ps, pe)
    texts = {f: snake_objects(t) for f, t in texts.items()}
    wires = cross_references(texts)
    dst.mkdir(parents=True, exist_ok=True)
    for fname, text in texts.items():
        (dst / fname).write_text(text, encoding="utf-8", newline="\n")
    write_main(dst, [p[0] for p in pages], wires, "".join(texts.values()), tabs, texts)
    print(len(texts), "forms;", len(wires), "references set by the window")


main()
