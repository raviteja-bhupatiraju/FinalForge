## `cclForm`: a typed form from a `.rfm` file designed in Final Forge,
## read at compile time (the Nim counterpart of `ccl::form!`).
##
##   cclForm HelloForm, "hello.rfm"
##
##   proc button1Click(self: HelloForm; sender: Button) =
##     self.Label1.caption = "Hello, " & self.Edit1.text
##
##   let app = newApp()
##   HelloForm.registerClasses(app)       # only the classes the form uses
##   let form = HelloForm.create(app)     # binds button1Click by its .rfm name
##   form.show(); app.run()
##
## Generated: the type, an accessor per component (`form.Edit1`, typed),
## `registerClasses`, and `create`, which binds every method the `.rfm`
## names (`OnClick = Button1Click`) to the proc of that name in camelCase
## (`button1Click`), taking `(form)`, `(form, sender)` or
## `(form, sender, args)`; `args` is the event's typed arguments
## (`TreeNodeArgs`, `PaintArgs` with `args.canvas`...) or plain `EventArgs`.
## The form type is of its class (`object of Form`): `form.close()`,
## `form.showModal()`.

import std/[macros, strutils, os, tables]
import ccl, ccl_classes
export ccl, ccl_classes

type RfmInfo = object
  root, rootClass: string
  comps: seq[(string, string)]          # name, class (not the root)
  methods: OrderedTable[string, seq[string]]  # method -> classes of the components naming it
  events: OrderedTable[string, seq[(string, string)]]  # method -> (class, event) naming it

proc parseRfm(text: string): RfmInfo =
  var stack: seq[(string, string)]
  for raw in text.splitLines:
    let t = raw.strip
    let lower = t.toLowerAscii
    var header = ""
    for k in ["object ", "inherited ", "inline "]:
      if lower.startsWith(k): header = t[k.len .. ^1]
    if header.len > 0:
      let parts = header.split(':')
      let name = parts[0].strip
      let cls = (if parts.len > 1: parts[1].strip.splitWhitespace()[0] else: name)
      if stack.len == 0:
        result.root = name
        result.rootClass = cls
      else:
        result.comps.add((name, cls))
      stack.add((name, cls))
    elif lower == "item":
      # A collection item (`Panels = < item ... end>`): its events are its owner's.
      if stack.len > 0: stack.add(stack[^1])
    elif lower == "end" or lower.startsWith("end>"):
      if stack.len > 0: discard stack.pop()
    elif '=' in t:
      let kv = t.split('=', 1)
      let k = kv[0].strip
      let v = kv[1].strip
      if k.len > 2 and k[0 .. 1].toLowerAscii == "on" and '.' notin k and v.len > 0 and
          v.allCharsInSet(IdentChars) and stack.len > 0:
        result.methods.mgetOrPut(v, @[]).add(stack[^1][1])
        result.events.mgetOrPut(v, @[]).add((stack[^1][1], k))

proc argsTypeOf(events: seq[(string, string)]): string =
  ## The typed arguments (`TreeNodeArgs`) all the events naming a method
  ## agree on (from the generated `cclEventArgs`); "" if none or mixed.
  for (cls, ev) in events:
    var t = ""
    for (c, e, a) in cclEventArgs:
      if cmpIgnoreCase(c, cls) == 0 and cmpIgnoreCase(e, ev) == 0:
        t = a
    if t == "" or (result != "" and result != t): return ""
    result = t

proc camel(s: string): string =
  ## `Button1Click` and `button1_click` -> `button1Click` (Final Forge's
  ## handler names; Nim ignores the underscores anyway).
  var up = false
  for i, ch in s:
    if ch == '_' and i > 0:
      up = true
    elif up:
      result.add ch.toUpperAscii
      up = false
    elif result.len == 0:
      result.add ch.toLowerAscii
    else:
      result.add ch

proc methodBindings(info: RfmInfo; t, unit, fe, prefix: string; quiet: seq[string] = @[]): string {.compileTime.} =
  ## `registerMethod` for each method the form names, bound to the proc of
  ## that name (`self`, then the sender and the arguments when it takes
  ## them); a method with no fitting proc is a compile-time warning, but
  ## for the `quiet` ones (an ancestor's, which its unit handles).
  for m, users in info.methods:
    let p = "`" & camel(m) & "`"
    var sender = users[0]
    for u in users:
      if cmpIgnoreCase(u, sender) != 0: sender = "Component"
    let at = argsTypeOf(info.events.getOrDefault(m))
    let reg = "    cclApp.registerMethod(\"" & prefix & m & "\", proc (s: Component; e: EventArgs) = "
    var first = true
    template branch(cond, call: string) =
      result.add (if first: "  when " else: "  elif ") & "compiles(" & cond & "):\n" & reg & call & ")\n"
      first = false
    # The sender typed as its class first, then as any component.
    var senders = @[sender]
    if sender != "Component": senders.add "Component"
    for st in senders:
      let conv = (if st == "Component": "s" else: "as" & st & "(s)")
      if at.len > 0:
        branch(p & "(default(" & t & "), default(" & st & "), default(" & at & "))", p & "(" & fe & ", " & conv & ", " & at & "(raw: e.raw))")
      branch(p & "(default(" & t & "), default(" & st & "), default(EventArgs))", p & "(" & fe & ", " & conv & ", e)")
      branch(p & "(default(" & t & "), default(" & st & "))", p & "(" & fe & ", " & conv & ")")
    branch(p & "(default(" & t & "))", p & "(" & fe & ")")
    let want = "proc " & camel(m) & "(self: " & t & "; sender: " & sender & (if at.len > 0: "; args: " & at else: "") & ")"
    if m in quiet:
      result.add "  else:\n    discard  # the ancestor's unit handles it\n"
    else:
      result.add "  else:\n    {.warning: \"" & unit & ": the form names " & m & ", but there is no " & want & ": the event is not handled\".}\n"

proc rfmExpr(text: string): string {.compileTime.} =
  ## The form's text as Nim source.  MSVC refuses a C string literal over 16380 bytes
  ## (`C2026`) and Nim writes a constant as one literal, so a long text is passed as pieces
  ## (cut at line ends) joined when the program starts.
  const piece = 8000
  if text.len <= piece: return escape(text)
  var parts: seq[string]
  var cur = ""
  for line in text.splitLines(keepEol = true):
    if cur.len + line.len > piece and cur.len > 0:
      parts.add escape(cur)
      cur = ""
    cur.add line
  if cur.len > 0: parts.add escape(cur)
  "cclJoin([" & parts.join(", ") & "])"

proc createProc(t, rfmConst: string): string {.compileTime.} =
  result = "proc create*(T: typedesc[" & t & "]; app: App): " & t & " =\n"
  result.add "  ## Loads the form (hidden; the first form created is the main form, `app.run()` shows it).\n"
  result.add "  " & t & ".registerMethods(app)\n"
  result.add "  let c = app.loadForm(" & rfmConst & ")\n"
  result.add "  " & t & "(raw: c.raw, id: c.id)\n"

macro cclCreateProc*(T: untyped; rfmConst: untyped; rfm: static string; unit: static string): untyped =
  ## The `create` of a form module Final Forge generates (`unit1_form.nim`),
  ## expanded at the end of the unit (`bindHandlers(Form1)`) so the
  ## handlers above it are seen: `Form1.create(app)` loads the form with
  ## each method its `.rfm` names (`OnClick = button1Click`) bound to the
  ## proc of that name, taking `(self)`, `(self, sender)` or
  ## `(self, sender, args)`; the sender typed as its class (`Component`
  ## when components of several classes share the handler), the arguments
  ## typed (`KeyArgs`) or `EventArgs`.  A method with no fitting proc is a
  ## compile-time warning: the event is not handled.  `rfmConst` is the
  ## form's text, or (an inherited form) the array of its ancestors' texts
  ## and its own; `rfm` is all of them, for the methods they name.
  let info = parseRfm(rfm)
  let t = $T
  var src = "proc registerMethods*(T: typedesc[" & t & "]; app: App) =\n"
  src.add "  ## Registers the handlers of the methods the form names (`create` does;\n  ## a form inheriting this one calls it first).\n"
  src.add "  let cclApp = app\n"
  src.add methodBindings(info, t, unit, t & "(raw: s.raw, id: ccl_form_of(s.raw, s.id))", "")
  src.add "  discard cclApp\n"
  src.add createProc(t, rfmExpr(rfm))
  when defined(cclDebugForm): echo src
  result = parseStmt(src)

macro cclCreateInheritedProc*(T, A: untyped; rfmConst: untyped; own, inherited: static string; unit: static string): untyped =
  ## `cclCreateProc` of a form inheriting form `A` (visual form
  ## inheritance): `create` registers `A`'s handlers (its unit's procs, for
  ## the events its `.rfm` names) then this form's, which override them,
  ## and loads the chain of texts `rfmConst` (the ancestors' first).  `own`
  ## is the form's text, `inherited` its ancestors'.
  let info = parseRfm(inherited & "\n" & own)
  let mine = parseRfm(own)
  var quiet: seq[string]
  for m in info.methods.keys:
    if not mine.methods.hasKey(m): quiet.add m
  let t = $T
  var src = "proc registerMethods*(T: typedesc[" & t & "]; app: App) =\n"
  src.add "  ## Registers the handlers of " & $A & " (its unit's), then this form's,\n  ## which override them.\n"
  src.add "  " & $A & ".registerMethods(app)\n"
  src.add "  let cclApp = app\n"
  src.add methodBindings(info, t, unit, t & "(raw: s.raw, id: ccl_form_of(s.raw, s.id))", "", quiet)
  src.add "  discard cclApp\n"
  src.add createProc(t, $rfmConst)
  when defined(cclDebugForm): echo src
  result = parseStmt(src)

macro cclFrameProc*(T: untyped; rfmConst: untyped; rfm: static string; unit: static string): untyped =
  ## The `registerClasses` of a frame's module (`frame1_form.nim`),
  ## expanded at the end of its unit (`bindHandlers(Frame1)`): registers
  ## the classes inside the frame, its handlers (each method its `.rfm`
  ## names, as `Frame1_<method>`: the frame's own) with `self` the frame
  ## instance the event is in, and the frame as a class the forms can hold.
  let info = parseRfm(rfm)
  let t = $T
  var src = "proc registerClasses*(T: typedesc[" & t & "]; app: App) =\n"
  src.add "  ## Registers the frame as a class (with the classes inside it and its handlers): before the forms that hold it are created.\n"
  src.add "  " & t & ".registerInnerClasses(app)\n"
  src.add "  let cclApp = app\n"
  src.add methodBindings(info, t, unit, t & "(raw: s.raw, id: ccl_frame_of(s.raw, s.id))", info.root & "_")
  src.add "  cclApp.registerFrame(\"" & info.root & "\", " & $rfmConst & ")\n"
  when defined(cclDebugForm): echo src
  result = parseStmt(src)

macro cclForm*(T: untyped; file: static string): untyped =
  # The form's folder, with `/` only: cross-compiling (--os:android) `parentDir` does not split a Windows path.
  let fn = lineInfoObj(T).filename.replace("\\", "/")
  let slash = fn.rfind('/')
  let dir = if slash < 0: "" else: fn[0 ..< slash]
  let text = staticRead(if dir.len == 0: file else: dir & "/" & file)
  let info = parseRfm(text)
  let t = $T
  var classes = @[info.rootClass]
  for (_, c) in info.comps:
    if c notin classes: classes.add c
  # A form type is of its class (`Form`): `form.showModal()`, `form.close()`.
  var src = "type " & t & "* = object of " & info.rootClass & "\n"
  src.add "let cclRfm" & t & " = " & rfmExpr(text) & "\n"
  for (name, cls) in info.comps:
    src.add "proc " & name & "*(f: " & t & "): " & cls & " = as" & cls & "(f.find(\"" & name & "\"))\n"
  src.add "proc registerClasses*(T: typedesc[" & t & "]; app: App) =\n"
  for c in classes:
    src.add "  app.register(" & c & ")\n"
  src.add "template create*(T: typedesc[" & t & "]; app: App): " & t & " {.dirty.} =\n  block:\n"
  src.add "    let cclApp = app\n"
  for m, users in info.methods:
    let p = camel(m)
    var sender = users[0]
    for u in users:
      if u != sender: sender = "Component"
    let conv = (if sender == "Component": "" else: "as" & sender)
    let fe = t & "(raw: s.raw, id: ccl_form_of(s.raw, s.id))"
    # Typed arguments (`args: TreeNodeArgs`, `args: PaintArgs`) first.
    let at = argsTypeOf(info.events.getOrDefault(m))
    if at.len > 0:
      src.add "    when compiles(" & p & "(default(" & t & "), default(" & sender & "), default(" & at & "))):\n"
      src.add "      cclApp.registerMethod(\"" & m & "\", proc (s: Component; e: EventArgs) = " & p & "(" & fe & ", " & conv & "(s), " & at & "(raw: e.raw)))\n"
      src.add "    elif compiles(" & p & "(default(" & t & "), default(" & sender & "), default(EventArgs))):\n"
    else:
      src.add "    when compiles(" & p & "(default(" & t & "), default(" & sender & "), default(EventArgs))):\n"
    src.add "      cclApp.registerMethod(\"" & m & "\", proc (s: Component; e: EventArgs) = " & p & "(" & fe & ", " & conv & "(s), e))\n"
    src.add "    elif compiles(" & p & "(default(" & t & "), default(" & sender & "))):\n"
    src.add "      cclApp.registerMethod(\"" & m & "\", proc (s: Component; e: EventArgs) = " & p & "(" & fe & ", " & conv & "(s)))\n"
    src.add "    elif compiles(" & p & "(default(" & t & "))):\n"
    src.add "      cclApp.registerMethod(\"" & m & "\", proc (s: Component; e: EventArgs) = " & p & "(" & fe & "))\n"
    src.add "    else:\n      {.hint: \"" & file & ": no proc " & p & " for method " & m & "\".}\n"
  src.add "    let c = cclApp.loadForm(cclRfm" & t & ")\n"
  src.add "    " & t & "(raw: c.raw, id: c.id)\n"
  when defined(cclDebugForm): echo src
  result = parseStmt(src)
