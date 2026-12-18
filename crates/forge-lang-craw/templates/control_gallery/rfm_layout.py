"""Rewrites of the Rust gallery's .rfm text that stand in for what Craw's `ui` classes cannot say, used by make_forms.py.

* Every control the Rust gallery shows gets its measured place (geometry.json: left, top, width, height relative to
  its parent's client area) and `anchors` for what its `Align` did, so a form reads the same in the designer (which
  runs no main.craw and applies no `align`) and in the window.  The BorderSpacing gaps are in those places already.
* `BorderSpacing.*` of a control without a measured place (a hidden page's) has no Craw property.  The gaps are taken
  out of the forms into SPACINGS, and main.craw sets them on the live controls (CCL's own property, through
  `ui_native("set", ...)`).
* A label's word wrap (Craw's Label has none) is baked in: its caption is broken into lines.
* `Action = SomeAction` (a button or tool button that takes its caption and hint from an action) becomes the action's
  `Caption` and `Hint` on the control itself.
"""
import re
from dataclasses import dataclass, field

@dataclass
class Node:
    """One `object` of the form: its property texts (one list of lines each) and its child objects."""
    name: str
    cls: str
    props: list = field(default_factory=list)
    kids: list = field(default_factory=list)

    def get(self, key):
        return next((p[0].split(" = ", 1)[1].strip() for p in self.props if p[0].strip().startswith(key + " = ")), None)

    def drop(self, prefix):
        self.props = [p for p in self.props if not p[0].strip().startswith(prefix)]

    def put(self, key, text):
        self.drop(key + " = ")
        self.props.append([f"{key} = {text}"])


OBJECT = re.compile(r"^\s*object (\w+): (\w+)\s*$")
PROP = re.compile(r"^\s*[\w.]+ = ")


def is_boundary(line, indent):
    """Whether `line` starts the next property or child of the object at `indent`, or ends it."""
    here = len(line) - len(line.lstrip())
    return (here == indent + 2 and bool(PROP.match(line) or OBJECT.match(line))) or (here == indent and line.strip() == "end")


def parse(lines, i):
    """(Node, index after its `end`) of the object whose `object` line is lines[i]."""
    m = OBJECT.match(lines[i])
    node = Node(m.group(1), m.group(2))
    indent = len(lines[i]) - len(lines[i].lstrip())
    i += 1
    while True:
        line = lines[i]
        here = len(line) - len(line.lstrip())
        if line.strip() == "end" and here == indent:
            return node, i + 1
        if OBJECT.match(line) and here == indent + 2:
            kid, i = parse(lines, i)
            node.kids.append(kid)
        elif PROP.match(line) and here == indent + 2:
            prop = [line.strip()]
            i += 1
            while not is_boundary(lines[i], indent):
                prop.append(lines[i].strip())
                i += 1
            node.props.append(prop)
        else:
            i += 1


def render(node, depth):
    pad = "  " * depth
    out = [f"{pad}object {node.name}: {node.cls}"]
    for prop in node.props:
        out += [f"{pad}  {prop[0]}"] + [f"{pad}    {l}" for l in prop[1:]]
    for kid in node.kids:
        out += render(kid, depth + 1)
    return out + [f"{pad}end"]


def spacing(node):
    """(left, top, right, bottom) of the control's BorderSpacing, or None."""
    keys = {k: node.get("BorderSpacing." + k) for k in ("Left", "Top", "Right", "Bottom", "Around")}
    if all(v is None for v in keys.values()):
        return None
    around = int(keys["Around"] or 0)
    return tuple(int(keys[k] or 0) + around for k in ("Left", "Top", "Right", "Bottom"))


GEOMETRY = {}  # page name -> {"size": [w, h], "c": {control: {"r": [left, top, width, height], "lines": [...]}}}
# Containers that lay their controls out themselves: a control in one keeps its Align and Anchors (only the place is
# written, for the designer), and its place does not grow with the container.
LAYOUT_PARENTS = {"FlowPanel", "GridPanel", "UniformGrid", "StackPanel", "PairSplitter", "PairSplitterSide", "Notebook",
                  "CardPanel", "Page", "NavigationPane", "NavPanePage", "Wizard", "WizardPage", "PageList", "ControlList",
                  "SplitView", "CategoryPanelGroup"}
# Containers whose controls are drawn from their own units (a tool bar's buttons, a view box's scaled content): untouched.
OPAQUE_PARENTS = {"ToolBar", "Viewbox"}
# Craw's classes that dock by default: without an `align` they would dock, so a placed one says `align = "none"`.
DOCKS = {"StatusBar", "ToolBar", "Splitter", "HeaderControl", "SplitView", "Card", "TabBar", "TabSet",
         "PageListTreeView", "ButtonPanel", "TabSheet", "WizardPage"}
ALIGN_ANCHORS = {"alTop": ("left", "top", "right"), "alBottom": ("left", "bottom", "right"),
                 "alLeft": ("left", "top", "bottom"), "alRight": ("right", "top", "bottom"),
                 "alClient": ("left", "top", "right", "bottom")}
AK = {"left": "akLeft", "top": "akTop", "right": "akRight", "bottom": "akBottom"}
SPACINGS = []  # (control name, (left, top, right, bottom)) of every control that had a BorderSpacing
COLUMNS = []   # (list view name, [(caption, width)]): the columns Craw sets with add_column
EXPANDED = []  # names of the trees whose items the Rust form marks as expanded
PATCHES = []   # (control name, CCL property, value): what Craw's classes lack, set on the live control
DROPS = set()  # `Class.prop` of the properties Craw's classes do not have (drops.txt)
# What is not a patch: accessibility texts and "parent" flags mean nothing here, and collections cannot be set.
NOT_PATCHED = ("Accessible", "Parent", "Items", "IconName")  # (icons need CCL's icons feature: the default runtime draws glyphs)
REFERENCES = ("DataSource", "Images")  # the properties whose value is another component's name
ACTIONS = {}   # action name -> (class, caption, hint, handler): the actions the controls take their texts from

# The captions CCL's standard actions give their controls (Craw's ui has no action classes).
STANDARD = {
    "EditCut": "Cut", "EditCopy": "Copy", "EditPaste": "Paste", "EditSelectAll": "Select all", "EditUndo": "Undo",
    "EditRedo": "Redo", "EditDelete": "Delete", "ListControlSelectAll": "Select all",
    "ListControlCopySelection": "Copy", "ListControlDeleteSelection": "Delete", "PreviousTab": "Previous tab",
    "NextTab": "Next tab", "FileOpen": "Open...", "FileSaveAs": "Save as...", "SearchFind": "Find",
    "SearchFindNext": "Find next", "SearchReplace": "Replace", "ColorSelect": "Color...", "BrowseURL": "Browse",
    "FileExit": "Exit",
}


def text_of(literal):
    """The text of a quoted Pascal string (`'a''b'` is a'b)."""
    return literal[1:-1].replace("''", "'") if literal else ""


def collect_actions(node):
    """Fills ACTIONS from every action object in the tree (a class of STANDARD, an Action or a CommandAction)."""
    for kid in node.kids:
        if kid.cls in STANDARD or kid.cls in ("Action", "CommandAction"):
            caption = text_of(kid.get("Caption")) or STANDARD.get(kid.cls, "")
            ACTIONS[kid.name] = (kid.cls, caption, text_of(kid.get("Hint")), kid.get("OnExecute"))
        collect_actions(kid)


def take_action(kid):
    """A control that takes its caption, hint and click handler from an action gets them itself."""
    action = kid.get("Action")
    _, caption, hint, handler = ACTIONS[action]
    kid.drop("Action = ")
    if not kid.get("Caption") and caption:
        kid.put("Caption", "'" + caption.replace("'", "''") + "'")
    if not kid.get("Hint") and hint:
        kid.put("Hint", "'" + hint.replace("'", "''") + "'")
    kid.put("OnClick", handler or snake_case(action) + "_click")


def snake_case(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()


def columns_of(kid):
    """[(caption, width)] of the Columns collection of a list view."""
    prop = next((p for p in kid.props if p[0].startswith("Columns = <")), [])
    found, caption = [], ""
    for line in prop:
        if line.startswith("Caption = "):
            caption = text_of(line.split(" = ", 1)[1])
        elif line.startswith("Width = "):
            found.append((caption, int(line.split(" = ", 1)[1])))
    return found


def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "_", name).lower()


def literal(key, text):
    """The Craw value of an rfm property text: a string, a number, a boolean, or an enumeration's name."""
    if text.startswith("'"):
        return '"' + text_of(text).replace("\\", "\\\\").replace('"', '\\"') + '"'
    if key in REFERENCES:
        return '"' + snake(text) + '"'
    return text if text in ("True", "False") or re.fullmatch(r"-?\d+(\.\d+)?", text) else '"' + text + '"'


def take_patches(kid):
    """The properties Craw's class does not have, out of the control into PATCHES."""
    for prop in list(kid.props):
        key = prop[0].split(" = ", 1)[0]
        patched = (len(prop) == 1 and "." not in key and not key.startswith(("On",) + NOT_PATCHED)
                   and f"{kid.cls}.{snake(key)}" in DROPS)
        if patched:
            PATCHES.append((kid.name, key, literal(key, prop[0].split(" = ", 1)[1].strip())))
            kid.props.remove(prop)


def anchors_of(node):
    """The edges a control keeps its distance to: those its Align implies, else its Anchors (left, top by default)."""
    align, anchors = node.get("Align"), node.get("Anchors")
    if align in ALIGN_ANCHORS:
        return set(ALIGN_ANCHORS[align])
    if anchors:
        return {k for k, v in AK.items() if v in anchors}
    return {"left", "top"}


def pascal(lines):
    return "#10".join("'" + line.replace("'", "''") + "'" for line in lines)


def place(kid, parent, entry):
    """The control's measured place (and its caption in lines): Left, Top, Width and Height first, `Align` turned into
    `Anchors` unless the parent lays its controls out (or docks them: a splitter's neighbours)."""
    x, y, w, h = entry["r"]
    for key in ("Left", "Top", "Width", "Height", "ClientWidth", "ClientHeight"):
        kid.drop(key + " = ")
    if parent.cls not in LAYOUT_PARENTS and not any(k.cls == "Splitter" for k in parent.kids):
        anchors = anchors_of(kid)
        kid.drop("Align = ")
        kid.drop("Anchors = ")
        if kid.cls in DOCKS:
            kid.put("Align", "alNone")
        if anchors != {"left", "top"}:
            kid.put("Anchors", "[" + ", ".join(AK[k] for k in AK if k in anchors) + "]")
    if "lines" in entry:
        kid.put("Caption", pascal(entry["lines"]))
        kid.drop("WordWrap = ")
    kid.props[0:0] = [[f"Left = {x}"], [f"Top = {y}"], [f"Width = {w}"], [f"Height = {h}"]]


def lift(node, geometry=None):
    """Takes out of the node's tree what Craw's forms cannot say, into the tables above: the BorderSpacing gaps, the
    properties Craw's classes lack, the list views' columns, the trees to expand; and lets an action's controls carry
    its texts.  `geometry` is the page's measured places (GEOMETRY): the controls in it are placed."""
    if geometry is None:
        geometry = GEOMETRY.get(node.name)
    for kid in node.kids:
        margins = spacing(kid)
        kid.drop("BorderSpacing.")
        entry = geometry["c"].get(kid.name) if geometry and node.cls not in OPAQUE_PARENTS else None
        if entry:
            place(kid, node, entry)
        elif margins and any(margins):
            SPACINGS.append((kid.name, margins))
        if kid.cls == "ListView":
            COLUMNS.append((kid.name, columns_of(kid)))
        if kid.cls == "TreeView" and any("#1'Expanded'" in line for p in kid.props for line in p):
            EXPANDED.append(kid.name)
        if kid.get("Action") in ACTIONS:
            take_action(kid)
        take_patches(kid)
        lift(kid, geometry if geometry and kid.cls not in OPAQUE_PARENTS else {"c": {}})
    if node.cls == "ToolBar":
        line_up_tools(node)
    return node


def line_up_tools(bar):
    """The buttons of a tool bar whose buttons got their captions from actions: the form places them for icons (23 wide),
    so each gets the width of its caption and the next one starts where it ends."""
    tools = [k for k in bar.kids if k.cls == "ToolButton" and k.get("Caption") and not k.get("Width")]
    left = 2
    if tools and not any(p[0] == bar.name and p[1] == "List" for p in PATCHES):
        PATCHES.append((bar.name, "List", "True"))  # (a flowing bar: the buttons are as wide as their captions)
    for tool in tools:
        width = 16 + 7 * len(text_of(tool.get("Caption")))
        tool.put("Left", str(left))
        tool.put("Width", str(width))
        left += width


def parse_text(text):
    lines = text.splitlines()
    return parse(lines, 0)[0]


def read_actions(text):
    """Collects the form's actions (the whole form's text) before its objects are converted."""
    collect_actions(parse_text(text))


def lifted(text):
    """The rfm text of one object (a page, the tool bar...) with what `lift` takes out of it gone."""
    return "\n".join(render(lift(parse_text(text)), 0)) + "\n"
