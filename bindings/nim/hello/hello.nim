## A form designed in Final Forge (hello.rfm), driven from Nim.
##
##   nim c -d:release -d:cclLibDir=$HOME/ccl-target/release hello.nim
##   ./hello              # the window (GTK on Linux, Win32 on Windows)
##   ./hello --selftest   # headless: fills the edit, clicks, checks the label
##
## tour.nim shows more: tree nodes, typed event arguments, a paint handler.

import std/os
import ../cclform

cclForm HelloForm, "hello.rfm"

var clicks = 0

# Handlers: named as in the .rfm (Button1Click -> button1Click).
proc button1Click(self: HelloForm; sender: Button) =
  inc clicks
  let name = self.Edit1.text
  let who = (if name.len > 0: name else: "stranger")
  self.Label1.caption = "Hello, " & who & "! (#" & $clicks & ")"
  self.ListBox1.add(who)        # a method: Items.Add

proc edit1KeyDown(self: HelloForm; sender: Edit; args: KeyArgs) =
  if args.key == 13:            # Enter greets (typed arguments: KeyArgs)
    self.Button1.click()

proc formCloseQuery(self: HelloForm; sender: Form; args: CloseQueryArgs) =
  args.canClose = true

when isMainModule:
  let selftest = paramCount() > 0 and paramStr(1) == "--selftest"
  let app = newApp(widgetset = (if selftest: "nogui" else: ""))
  when defined(cclFull): app.registerAll()   # every class (size comparison)
  else: HelloForm.registerClasses(app)       # Form, Edit, Button, Label, ListBox only
  let form = HelloForm.create(app)

  # A closure handler, bound in code (no .rfm entry needed).
  form.Edit1.onChange = proc () =
    form.Button1.enabled = true

  if selftest:
    form.Edit1.text = "Nim"
    form.Button1.click()
    doAssert form.Label1.caption == "Hello, Nim! (#1)", form.Label1.caption
    form.Edit1.text = ""
    form.Button1.click()
    doAssert form.Label1.caption == "Hello, stranger! (#2)"
    # Methods by name, typed: the list box's items.
    doAssert form.ListBox1.items == @["Nim", "stranger"], $form.ListBox1.items
    doAssert form.ListBox1.count == 2
    doAssert form.ListBox1.indexOf("stranger") == 1
    form.ListBox1.delete(0)
    doAssert form.ListBox1.item(0) == "stranger"
    # Generic access by path, and errors as exceptions.
    form.Label1["Font.Size"] = "14"
    doAssert form.Label1.getInt("Font.Size") == 14
    try:
      discard form.Label1["NoSuchProp"]
      doAssert false
    except CclError as e:
      echo "expected error: ", e.msg
    try:
      discard form.ListBox1.item(7)
      doAssert false
    except CclError as e:
      echo "expected error: ", e.msg
    echo "selftest ok: ", form.Label1.caption, " | classes: Form Edit Button Label ListBox"
  else:
    if existsEnv("CCL_DEMO"):          # pre-fill and click (for screenshots)
      form.Edit1.text = getEnv("CCL_DEMO")
      form.Button1.click()
    form.show()
    app.run()
