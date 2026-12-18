## CCL's methods and event arguments from Nim: tree nodes, list items,
## grid cells, memo lines, typed event arguments (`TreeNodeArgs`,
## `TreeChangingArgs`, `CloseQueryArgs`) and a paint handler drawing on a
## PaintBox through the canvas.
##
##   nim c -d:release -d:cclLibDir=$HOME/ccl-target/release tour.nim
##   ./tour               # the window
##   ./tour --selftest    # headless checks

import std/[os, strutils]
import ../cclform

cclForm TourForm, "tour.rfm"

var allowClose = true

proc treeView1Changing(self: TourForm; sender: TreeView; args: TreeChangingArgs) =
  # `allow` is a var parameter: refuse to select the locked node.
  if args.node >= 0 and sender.nodeText(args.node) == "Locked":
    args.allow = false

proc treeView1Change(self: TourForm; sender: TreeView; args: TreeNodeArgs) =
  if args.node >= 0:
    self.Label1.caption = "Selected " & sender.nodeText(args.node)
    self.Memo1.append("changed to " & sender.nodeText(args.node))

proc paintBox1Paint(self: TourForm; sender: PaintBox; args: PaintArgs) =
  # Paint time: draw through the canvas (pen, brush, font).
  let c = args.canvas
  let r = args.rect
  c.setBrush(0x3366CC)
  c.fillRect(r)
  c.setPen(0xFFCC00, 2)
  c.line(0, r.bottom - 1, r.right - 1, r.bottom - 1)
  c.setBrushStyle("bsClear")
  c.setFont("", 11, 0xFFFFFF)
  let text = "Nim paints"
  c.textOut((r.right - c.textWidth(text)) div 2, 8, text)
  c.setBrush(0xFFFFFF)
  c.ellipse(rect(8, 40, 32, 64))

proc formCloseQuery(self: TourForm; sender: Form; args: CloseQueryArgs) =
  args.canClose = allowClose

proc fill(form: TourForm): tuple[root, cat, locked: int] =
  let tv = form.TreeView1
  let root = tv.addNode(-1, "Animals")
  let cat = tv.addNode(root, "Cat")
  discard tv.addNode(root, "Dog")
  let locked = tv.addNode(root, "Locked")
  discard tv.addNode(-1, "Plants")
  tv.expand(root, true)
  for name in ["alpha", "beta", "gamma"]:
    form.ListBox1.add(name)
  let g = form.StringGrid1
  for c in 0 ..< g.colCount:
    g.setCell(c, 0, "Col " & $c)
  g.setCell(1, 1, "x")
  form.Memo1.setLines(["Methods from Nim:", "nodes, items, cells, lines"])
  (root, cat, locked)

when isMainModule:
  let selftest = paramCount() > 0 and paramStr(1) == "--selftest"
  let app = newApp(widgetset = (if selftest: "nogui" else: ""))
  TourForm.registerClasses(app)
  let form = TourForm.create(app)
  let (root, cat, locked) = fill(form)

  if selftest:
    let tv = form.TreeView1
    doAssert tv.nodeCount == 5
    doAssert tv.nodeChildCount(-1) == 2 and tv.nodeChildCount(root) == 3
    doAssert tv.nodeParent(cat) == root and tv.nodeLevel(cat) == 1
    tv.select(cat)
    doAssert tv.selected == cat
    doAssert form.Label1.caption == "Selected Cat", form.Label1.caption
    tv.select(locked)                      # refused by OnChanging
    doAssert tv.selected == cat
    tv.setNodeText(cat, "Lion")
    doAssert tv.findNode("Lion") == cat
    doAssert form.ListBox1.items == @["alpha", "beta", "gamma"]
    doAssert form.StringGrid1.cell(1, 1) == "x" and form.StringGrid1.cell(2, 0) == "Col 2"
    doAssert form.Memo1.lineCount == 3, $form.Memo1.lines
    doAssert "Add(text: Str): Int" in form.ListBox1.methodList()
    # The paint handler drew: the brush color away from text and line.
    form.show()
    app.sync()
    let px = form.PaintBox1.controlPixel(150, 40)
    doAssert px == 0x3366CC, toHex(px)
    doAssert form.PaintBox1.controlPixel(20, 52) == 0xFFFFFF, "the white ellipse"
    # A form method, and a var parameter of OnCloseQuery.
    allowClose = false
    doAssert not form.close()
    allowClose = true
    echo "tour selftest ok: tree, list, grid, memo, typed args, paint (pixel ", toHex(px, 6), ")"
  else:
    form.show()
    app.run()
