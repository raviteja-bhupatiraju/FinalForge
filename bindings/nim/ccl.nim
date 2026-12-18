## CCL for Nim: the C ABI (libccl.a, linked statically unless -d:cclDynamic) and a thin
## idiomatic layer over it.  Typed classes are in `ccl_classes` (generated
## from CCL's reflection); forms come from `.rfm` files via `cclform`.
##
## Errors raise `CclError`.  Handlers are Nim closures; an exception that
## escapes one is reported on stderr and never unwinds into Rust.

import std/strutils

const cclLibDir* {.strdefine.} = ""   ## -d:cclLibDir=... (where libccl.a is)
const cclNativeLibs* {.strdefine.} = ""
  ## -d:cclNativeLibs=...: the system libraries the static library needs
  ## (what `rustc --print native-static-libs` said when it was built; Final
  ## Forge's config.nims passes them).  Empty: the usual ones.

proc cclQuoted(path: string): string {.compileTime.} =
  if ' ' in path: "\"" & path & "\"" else: path

when defined(cclDynamic) and not defined(android):
  # -d:cclDynamic (Final Forge's Debug builds): the shared library, a link of a fraction of a
  # second and a small program that needs the library at run time.  Windows: ccl.dll (in
  # cclLibDir/dll, put beside the program) through its import library, or the DLL itself for
  # MinGW; elsewhere libccl.so, found again at run time through the rpath.
  when defined(windows):
    when defined(vcc):
      {.passL: cclQuoted(cclLibDir & "/dll/ccl.dll.lib").}
    else:
      {.passL: cclQuoted(cclLibDir & "/dll/ccl.dll").}
  else:
    {.passL: "-L" & cclQuoted(cclLibDir) & " -lccl -Wl,-rpath," & cclQuoted(cclLibDir).}
elif defined(windows):
  {.passL: cclQuoted(cclLibDir & "/ccl.lib").}
  when cclNativeLibs.len > 0:
    {.passL: cclNativeLibs.}
  elif defined(vcc):
    {.passL: "kernel32.lib user32.lib gdi32.lib comctl32.lib comdlg32.lib shell32.lib ole32.lib oleaut32.lib uuid.lib msimg32.lib winspool.lib ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib dbghelp.lib".}
  else:
    {.passL: "-lkernel32 -luser32 -lgdi32 -lcomctl32 -lcomdlg32 -lshell32 -lole32 -loleaut32 -luuid -lmsimg32 -lwinspool -lws2_32 -luserenv -lbcrypt -lntdll -ladvapi32 -ldbghelp".}
  # Drop the classes a program does not register (see ccl_register_<Name>).
  when defined(vcc):
    {.passL: "/OPT:REF".}
  else:
    {.passL: "-Wl,--gc-sections".}
elif defined(android):
  # The program is `libapp.so`, next to `libccl.so` (CCL's C library and the activity), which it links dynamically.
  {.passL: "-L" & cclQuoted(cclLibDir) & " -lccl -llog".}
else:
  {.passL: cclQuoted(cclLibDir & "/libccl.a").}
  # What `rustc --print native-static-libs` lists for the staticlib.  GTK is
  # not here: CCL loads it with dlopen when the program starts.
  when cclNativeLibs.len > 0:
    {.passL: cclNativeLibs.}
  else:
    {.passL: "-ldl -lgcc_s -lutil -lrt -lpthread -lm -lc".}
  # Drop the classes a program does not register (see ccl_register_<Name>).
  {.passL: "-Wl,--gc-sections".}

type
  CclAppRaw* {.incompleteStruct.} = object
  CclArgsRaw* {.incompleteStruct.} = object
  CclSenderRaw* {.incompleteStruct.} = object
  CclProgressRaw* {.incompleteStruct.} = object
  CclId* = uint64
  CclEventFn* = proc (app: ptr CclAppRaw; sender: CclId; args: ptr CclArgsRaw; user: pointer) {.cdecl.}
  CclFreeFn* = proc (user: pointer) {.cdecl.}
  CclJobFn* = proc (app: ptr CclAppRaw; user: pointer) {.cdecl.}
  CclProgressFn* = proc (app: ptr CclAppRaw; value: int64; text: cstring; user: pointer) {.cdecl.}
  CclWorkFn* = proc (user: pointer) {.cdecl.}
  CclValue* {.bycopy.} = object
    ## A method argument or result, an event argument field (`ccl.h`).
    kind*: int32
    b*: int32
    i*: int64
    f*: float64
    s*: cstring
    r*: array[4, int32]

const
  vkNil* = 0'i32
  vkBool* = 1'i32
  vkInt* = 2'i32
  vkFloat* = 3'i32
  vkStr* = 4'i32
  vkColor* = 5'i32
  vkRef* = 6'i32
  vkList* = 7'i32
  vkRect* = 8'i32
  vkPoint* = 9'i32

const
  CclNone* = high(uint64)
  CclAppFull* = 1'u32

{.push importc, cdecl.}
proc ccl_app_new*(flags: uint32; widgetset: cstring): ptr CclAppRaw
proc ccl_abi_version*(): uint32
proc ccl_version*(): cstring
proc ccl_app_free*(app: ptr CclAppRaw): int32
proc ccl_last_error*(): cstring
proc ccl_load_warnings*(app: ptr CclAppRaw): cstring
proc ccl_register_all*(app: ptr CclAppRaw): int32
proc ccl_material_dark*(app: ptr CclAppRaw; dark: int32): int32
proc ccl_register_class*(app: ptr CclAppRaw; name: cstring): int32
proc ccl_register_method*(app: ptr CclAppRaw; meth: cstring; cb: CclEventFn; user: pointer; free: CclFreeFn): int32
proc ccl_load_form*(app: ptr CclAppRaw; rfm: cstring; outForm: ptr CclId): int32
proc ccl_find*(app: ptr CclAppRaw; owner: CclId; name: cstring): CclId
proc ccl_main_form*(app: ptr CclAppRaw): CclId
proc ccl_form_of*(app: ptr CclAppRaw; id: CclId): CclId
proc ccl_component_name*(app: ptr CclAppRaw; id: CclId): cstring
proc ccl_component_class*(app: ptr CclAppRaw; id: CclId): cstring
proc ccl_get_str*(app: ptr CclAppRaw; id: CclId; path: cstring; outp: ptr cstring): int32
proc ccl_get_int*(app: ptr CclAppRaw; id: CclId; path: cstring; outp: ptr int64): int32
proc ccl_get_bool*(app: ptr CclAppRaw; id: CclId; path: cstring; outp: ptr bool): int32
proc ccl_set_str*(app: ptr CclAppRaw; id: CclId; path, value: cstring): int32
proc ccl_set_int*(app: ptr CclAppRaw; id: CclId; path: cstring; value: int64): int32
proc ccl_set_bool*(app: ptr CclAppRaw; id: CclId; path: cstring; value: bool): int32
proc ccl_prop_kind*(app: ptr CclAppRaw; id: CclId; path: cstring): int32
proc ccl_prop_list*(app: ptr CclAppRaw; id: CclId; outp: ptr cstring): int32
proc ccl_bind_event*(app: ptr CclAppRaw; id: CclId; event: cstring; cb: CclEventFn; user: pointer; free: CclFreeFn): int32
proc ccl_args_kind*(args: ptr CclArgsRaw): int32
proc ccl_args_get_int*(args: ptr CclArgsRaw; field: cstring; outp: ptr int64): int32
proc ccl_args_set_int*(args: ptr CclArgsRaw; field: cstring; value: int64): int32
proc ccl_args_set_bool*(args: ptr CclArgsRaw; field: cstring; value: bool): int32
proc ccl_args_get_str*(args: ptr CclArgsRaw; field: cstring; outp: ptr cstring): int32
proc ccl_args_set_str*(args: ptr CclArgsRaw; field, value: cstring): int32
proc ccl_args_type*(args: ptr CclArgsRaw): cstring
proc ccl_args_fields*(args: ptr CclArgsRaw; outp: ptr cstring): int32
proc ccl_args_get*(args: ptr CclArgsRaw; field: cstring; outp: ptr CclValue): int32
proc ccl_args_set*(args: ptr CclArgsRaw; field: cstring; value: ptr CclValue): int32
proc ccl_call*(app: ptr CclAppRaw; id: CclId; meth: cstring; argv: ptr CclValue; argc: int32; outp: ptr CclValue): int32
proc ccl_method_list*(app: ptr CclAppRaw; id: CclId; outp: ptr cstring): int32
proc ccl_canvas_call*(args: ptr CclArgsRaw; meth: cstring; argv: ptr CclValue; argc: int32; outp: ptr CclValue): int32
proc ccl_control_pixel*(app: ptr CclAppRaw; id: CclId; x, y: int32; outp: ptr uint32): int32
proc ccl_show_form*(app: ptr CclAppRaw; form: CclId): int32
proc ccl_hide_form*(app: ptr CclAppRaw; form: CclId): int32
proc ccl_show_modal*(app: ptr CclAppRaw; form: CclId): int32
proc ccl_run*(app: ptr CclAppRaw): int32
proc ccl_terminate*(app: ptr CclAppRaw): int32
proc ccl_process_messages*(app: ptr CclAppRaw): int32
proc ccl_sync*(app: ptr CclAppRaw): int32
proc ccl_pump*(app: ptr CclAppRaw; n: uint32): int32
proc ccl_click*(app: ptr CclAppRaw; id: CclId): int32
proc ccl_message_dlg*(app: ptr CclAppRaw; caption, msg: cstring; typ: int32; buttons: uint32): int32
proc ccl_show_message*(app: ptr CclAppRaw; msg: cstring): int32
proc ccl_sender_new*(app: ptr CclAppRaw): ptr CclSenderRaw
proc ccl_sender_queue*(s: ptr CclSenderRaw; job: CclJobFn; user: pointer): int32
proc ccl_sender_free*(s: ptr CclSenderRaw)
proc ccl_load_form_chain*(app: ptr CclAppRaw; texts: ptr cstring; count: int32; outForm: ptr CclId): int32
proc ccl_register_frame*(app: ptr CclAppRaw; cls, rfm: cstring): int32
proc ccl_frame_of*(app: ptr CclAppRaw; id: CclId): CclId
proc ccl_progress_new*(app: ptr CclAppRaw; cb: CclProgressFn; user: pointer; free: CclFreeFn): ptr CclProgressRaw
proc ccl_progress_report*(p: ptr CclProgressRaw; value: int64; text: cstring): int32
proc ccl_progress_free*(p: ptr CclProgressRaw)
proc ccl_run_background*(app: ptr CclAppRaw; work: CclWorkFn; done: CclJobFn; user: pointer): int32
proc ccl_set_taskbar_progress*(app: ptr CclAppRaw; form: CclId; state: int32; completed, total: uint64): int32
{.pop.}

# ---------------------------------------------------------------------------
# The idiomatic layer
# ---------------------------------------------------------------------------

type
  CclError* = object of CatchableError
    code*: int

  AppObj* = object
    raw*: ptr CclAppRaw
  App* = ref AppObj
    ## Owns the application; freed with it.

  Component* = object of RootObj
    ## A component of a running app, by id (a stale id raises).  Holds no
    ## reference to the `App`, so handlers do not keep it alive.
    raw*: ptr CclAppRaw
    id*: CclId

  EventArgs* = object of RootObj
    ## The arguments of the running event (valid inside the handler).
    ## The generated types (`TreeNodeArgs`, `PaintArgs`...) add typed
    ## fields.
    raw*: ptr CclArgsRaw

  Canvas* = object
    ## The canvas of a paint-time event (`args.canvas`), valid inside it.
    raw*: ptr CclArgsRaw

  Rect* = object
    left*, top*, right*, bottom*: int
  Point* = object
    x*, y*: int

  ArgsKind* = enum
    akNone, akMouse, akMouseMove, akMouseWheel, akKey, akKeyPress, akCloseQuery, akClose, akString, akOther

  ModalResult* = enum
    mrNone, mrOk, mrCancel, mrAbort, mrRetry, mrIgnore, mrYes, mrNo, mrAll, mrNoToAll, mrYesToAll, mrClose
  MsgDlgType* = enum
    mtWarning, mtError, mtInformation, mtConfirmation, mtCustom
  MsgDlgBtn* = enum
    mbYes, mbNo, mbOK, mbCancel, mbAbort, mbRetry, mbIgnore, mbAll, mbNoToAll, mbYesToAll, mbClose

proc `=destroy`(a: AppObj) =
  if a.raw != nil:
    discard ccl_app_free(a.raw)

proc `=copy`(a: var AppObj; b: AppObj) {.error.}

proc check*(code: int32) {.inline.} =
  if code < 0:
    raise (ref CclError)(code: code.int, msg: $ccl_last_error())

proc newApp*(full: static bool = false; widgetset = ""): App =
  ## `full` registers every class; otherwise register what the forms use
  ## (`MyForm.registerClasses(app)`), so only that is linked.
  const wantAbi = 1'u32
  if ccl_abi_version() != wantAbi:
    raise (ref CclError)(code: -9, msg: "ccl library has ABI version " & $ccl_abi_version() &
      " (" & $ccl_version() & "), this binding needs " & $wantAbi & ": use the matching ccl library")
  let raw = ccl_app_new(0, widgetset.cstring)
  if raw == nil:
    raise (ref CclError)(code: -8, msg: $ccl_last_error())
  result = App(raw: raw)
  when full:   # compile-time, so a lean program never references every class
    check ccl_register_all(raw)

proc toComponent*(app: App; id: CclId): Component = Component(raw: app.raw, id: id)

# ---- components and properties ---------------------------------------------

proc name*(c: Component): string =
  let s = ccl_component_name(c.raw, c.id)
  if s == nil: check(-2)
  $s

proc className*(c: Component): string =
  let s = ccl_component_class(c.raw, c.id)
  if s == nil: check(-2)
  $s

proc find*(owner: Component; name: string): Component =
  ## The component `name` of a form; raises when there is none.
  let id = ccl_find(owner.raw, owner.id, name.cstring)
  if id == CclNone: check(-2)
  Component(raw: owner.raw, id: id)

proc form*(c: Component): Component =
  ## The form `c` belongs to (a form is its own).
  Component(raw: c.raw, id: ccl_form_of(c.raw, c.id))

proc getStr*(c: Component; path: string): string =
  var s: cstring
  check ccl_get_str(c.raw, c.id, path.cstring, addr s)
  $s
proc setStr*(c: Component; path, v: string) = check ccl_set_str(c.raw, c.id, path.cstring, v.cstring)
proc getInt*(c: Component; path: string): int =
  var i: int64
  check ccl_get_int(c.raw, c.id, path.cstring, addr i)
  i.int
proc setInt*(c: Component; path: string; v: int) = check ccl_set_int(c.raw, c.id, path.cstring, v.int64)
proc getBool*(c: Component; path: string): bool =
  check ccl_get_bool(c.raw, c.id, path.cstring, addr result)
proc setBool*(c: Component; path: string; v: bool) = check ccl_set_bool(c.raw, c.id, path.cstring, v)
proc getFloat*(c: Component; path: string): float = parseFloat(c.getStr(path))
proc setFloat*(c: Component; path: string; v: float) = c.setStr(path, $v)

proc `[]`*(c: Component; path: string): string = c.getStr(path)
  ## Any property by path, as text: `c["Font.Size"]`.
proc `[]=`*(c: Component; path, v: string) = c.setStr(path, v)

proc click*(c: Component) = check ccl_click(c.raw, c.id)
  ## Clicks a control as the user would.

proc propList*(c: Component): seq[string] =
  var s: cstring
  check ccl_prop_list(c.raw, c.id, addr s)
  ($s).splitLines()

# ---- event arguments --------------------------------------------------------

proc kind*(a: EventArgs): ArgsKind = ArgsKind(min(ccl_args_kind(a.raw), ord(high(ArgsKind)).int32))
proc argsType*(a: EventArgs): string = $ccl_args_type(a.raw)
  ## `TreeNodeArgs`, `PaintArgs`, `()`...
proc fields*(a: EventArgs): seq[string] =
  ## `name:Kind` per field.
  var s: cstring
  check ccl_args_fields(a.raw, addr s)
  ($s).splitLines()
proc getInt*(a: EventArgs; field: string): int =
  var i: int64
  check ccl_args_get_int(a.raw, field.cstring, addr i)
  i.int
proc setInt*(a: EventArgs; field: string; v: int) = check ccl_args_set_int(a.raw, field.cstring, v.int64)
proc x*(a: EventArgs): int = a.getInt("x")
proc y*(a: EventArgs): int = a.getInt("y")
proc button*(a: EventArgs): int = a.getInt("button")
proc shift*(a: EventArgs): int = a.getInt("shift")
proc key*(a: EventArgs): int = a.getInt("key")
proc `key=`*(a: EventArgs; v: int) = a.setInt("key", v)
proc ch*(a: EventArgs): string =
  var s: cstring
  check ccl_args_get_str(a.raw, "text", addr s)
  $s
proc `ch=`*(a: EventArgs; v: string) = check ccl_args_set_str(a.raw, "text", v.cstring)
proc canClose*(a: EventArgs): bool = a.getInt("can_close") != 0
proc `canClose=`*(a: EventArgs; v: bool) = check ccl_args_set_bool(a.raw, "can_close", v)
proc value*(a: EventArgs): string =
  var s: cstring
  check ccl_args_get_str(a.raw, "value", addr s)
  $s

# ---- values, methods, typed arguments, the canvas ---------------------------

proc rect*(left, top, right, bottom: int): Rect = Rect(left: left, top: top, right: right, bottom: bottom)
proc point*(x, y: int): Point = Point(x: x, y: y)

proc rv*(v: bool): CclValue = CclValue(kind: vkBool, b: v.int32)
proc rv*(v: int): CclValue = CclValue(kind: vkInt, i: v.int64)
proc rv*(v: float): CclValue = CclValue(kind: vkFloat, f: v)
proc rv*(v: string): CclValue = CclValue(kind: vkStr, s: v.cstring)
  ## Borrows `v`: it must outlive the call (a parameter or a variable).
proc rvColor*(rgb: int): CclValue = CclValue(kind: vkColor, i: rgb.int64)
  ## A color, 0xRRGGBB.
proc rv*(v: Component): CclValue = CclValue(kind: vkRef, i: cast[int64](v.id))
proc rvNone*(): CclValue = CclValue(kind: vkRef, i: cast[int64](CclNone))
proc rv*(v: Rect): CclValue = CclValue(kind: vkRect, r: [v.left.int32, v.top.int32, v.right.int32, v.bottom.int32])
proc rv*(v: Point): CclValue = CclValue(kind: vkPoint, r: [v.x.int32, v.y.int32, 0, 0])
proc rvList*(lines: string): CclValue = CclValue(kind: vkList, s: lines.cstring)
  ## A list as its lines joined by '\n' (borrowed; see `joinLines`).

proc joinLines*(items: openArray[string]): string = items.join("\n")

proc toBool*(v: CclValue): bool = v.b != 0 or (v.kind == vkInt and v.i != 0)
proc toInt*(v: CclValue): int = (if v.kind == vkFloat: v.f.int else: v.i.int)
proc toFloat*(v: CclValue): float = (if v.kind == vkFloat: v.f else: v.i.float)
proc toStr*(v: CclValue): string = (if v.s == nil: "" else: $v.s)
proc toColor*(v: CclValue): int = v.i.int
proc toList*(v: CclValue): seq[string] =
  if v.s == nil or v.s[0] == '\0': @[] else: ($v.s).split('\n')
proc toRect*(v: CclValue): Rect = rect(v.r[0], v.r[1], v.r[2], v.r[3])
proc toPoint*(v: CclValue): Point = point(v.r[0], v.r[1])
proc toComponent*(v: CclValue; raw: ptr CclAppRaw): Component =
  Component(raw: raw, id: cast[CclId](v.i))
proc isNil*(c: Component): bool = c.id == CclNone

proc callMethod*(c: Component; name: string; args: varargs[CclValue]): CclValue =
  ## Calls method `name` of `c` (`c.callMethod("Add", rv("x"))`); the
  ## generated wrappers (`listBox.add("x")`) are typed.
  let argv = if args.len > 0: unsafeAddr args[0] else: nil
  check ccl_call(c.raw, c.id, name.cstring, argv, args.len.int32, addr result)

proc methodList*(c: Component): seq[string] =
  ## `Name(param: Kind): Kind` per method.
  var s: cstring
  check ccl_method_list(c.raw, c.id, addr s)
  ($s).splitLines()

proc canvas*(a: EventArgs): Canvas = Canvas(raw: a.raw)
  ## The canvas of a paint-time event (`OnPaint`, `OnDrawItem`...).
proc callMethod*(c: Canvas; name: string; args: varargs[CclValue]): CclValue =
  let argv = if args.len > 0: unsafeAddr args[0] else: nil
  check ccl_canvas_call(c.raw, name.cstring, argv, args.len.int32, addr result)

proc getField*(a: EventArgs; field: string): CclValue =
  check ccl_args_get(a.raw, field.cstring, addr result)
proc setField*(a: EventArgs; field: string; v: CclValue) =
  var x = v
  check ccl_args_set(a.raw, field.cstring, addr x)

proc controlPixel*(c: Component; x, y: int): int =
  ## Pixel (x, y) of control `c` painted offscreen, 0xRRGGBB (tests).
  var p: uint32
  check ccl_control_pixel(c.raw, c.id, x.int32, y.int32, addr p)
  p.int

# ---- handlers ---------------------------------------------------------------

type
  Handler* = proc (sender: Component; args: EventArgs)
  HandlerBox = ref object
    fn: Handler

proc trampoline(app: ptr CclAppRaw; sender: CclId; args: ptr CclArgsRaw; user: pointer) {.cdecl.} =
  let box = cast[HandlerBox](user)
  try:
    box.fn(Component(raw: app, id: sender), EventArgs(raw: args))
  except Exception as e:
    # Never unwind into Rust.
    stderr.writeLine "ccl: unhandled ", $e.name, " in an event handler: ", e.msg

proc freeBox(user: pointer) {.cdecl.} =
  GC_unref(cast[HandlerBox](user))

proc boxed(h: Handler): pointer =
  let b = HandlerBox(fn: h)
  GC_ref(b)
  cast[pointer](b)

proc bindEvent*(c: Component; event: string; h: Handler) =
  ## Binds a closure to an event (`"OnClick"`).
  let p = boxed(h)
  let r = ccl_bind_event(c.raw, c.id, event.cstring, trampoline, p, freeBox)
  if r < 0: check r
proc bindEvent*(c: Component; event: string; h: proc ()) =
  c.bindEvent(event, proc (s: Component; a: EventArgs) = h())
proc bindEvent*(c: Component; event: string; h: proc (sender: Component)) =
  c.bindEvent(event, proc (s: Component; a: EventArgs) = h(s))
proc bindEvent*(c: Component; event: string; h: proc (args: EventArgs)) =
  c.bindEvent(event, proc (s: Component; a: EventArgs) = h(a))

proc registerMethod*(app: App; name: string; h: Handler) =
  ## A method the `.rfm` names (`OnClick = Button1Click`), bound when the
  ## form loads (before `OnCreate` fires).
  check ccl_register_method(app.raw, name.cstring, trampoline, boxed(h), freeBox)

# ---- the app ---------------------------------------------------------------

proc registerAll*(app: App) = check ccl_register_all(app.raw)
proc registerClass*(app: App; name: string) = check ccl_register_class(app.raw, name.cstring)
  ## A class by its `.rfm` name: it links every class (the generated
  ## `register` per class links only that one).

proc loadForm*(app: App; rfm: string): Component =
  var id: CclId
  check ccl_load_form(app.raw, rfm.cstring, addr id)
  let w = $ccl_load_warnings(app.raw)
  if w.len > 0:
    for line in w.splitLines: stderr.writeLine "ccl: ", line
  Component(raw: app.raw, id: id)

proc loadForm*(app: App; rfms: openArray[string]): Component =
  ## An inherited form: its first ancestor's `.rfm` text first, the form's
  ## own (`inherited Form2: Form1`) last.
  var texts = newSeq[cstring](rfms.len)
  for i, t in rfms: texts[i] = t.cstring
  var id: CclId
  check ccl_load_form_chain(app.raw, (if texts.len > 0: addr texts[0] else: nil), texts.len.int32, addr id)
  let w = $ccl_load_warnings(app.raw)
  if w.len > 0:
    for line in w.splitLines: stderr.writeLine "ccl: ", line
  Component(raw: app.raw, id: id)

proc registerFrame*(app: App; className, rfm: string) =
  ## Registers a frame (a user component designed in Final Forge) as class
  ## `className`, so forms can hold it; before the forms load.
  check ccl_register_frame(app.raw, className.cstring, rfm.cstring)

proc show*(form: Component) = check ccl_show_form(form.raw, form.id)
proc hide*(form: Component) = check ccl_hide_form(form.raw, form.id)
proc showModal*(form: Component): ModalResult =
  let r = ccl_show_modal(form.raw, form.id)
  check r
  ModalResult(r)
proc run*(app: App) = check ccl_run(app.raw)
proc cclJoin*(parts: openArray[string]): string =
  ## The pieces of a long form text, joined (see `cclform.rfmExpr`).
  for p in parts: result.add p

proc setMaterialDark*(app: App; dark: bool) = check ccl_material_dark(app.raw, int32(dark))
  ## The Material look, dark or light (a runtime built for Skia; the Skia widgetset starts light).
proc terminate*(c: Component) = check ccl_terminate(c.raw)
  ## From a handler: ends the message loop.
proc terminate*(app: App) = check ccl_terminate(app.raw)
proc processMessages*(app: App) = check ccl_process_messages(app.raw)
proc sync*(app: App) = check ccl_sync(app.raw)
proc pump*(app: App; n = 1) = check ccl_pump(app.raw, n.uint32)
proc mainForm*(app: App): Component = Component(raw: app.raw, id: ccl_main_form(app.raw))

proc messageDlg*(c: Component | App; caption, msg: string; typ = mtInformation; buttons: set[MsgDlgBtn] = {mbOK}): ModalResult =
  var bits = 0'u32
  for b in buttons: bits = bits or (1'u32 shl ord(b))
  let r = ccl_message_dlg(c.raw, caption.cstring, msg.cstring, ord(typ).int32, bits)
  check r
  ModalResult(r)

proc showMessage*(c: Component | App; msg: string) = check ccl_show_message(c.raw, msg.cstring)

# ---- other threads: jobs, progress, background work -------------------------

type
  Progress* = object
    ## A progress reporter (`IProgress<T>`): worker threads `report`, the
    ## handler runs on the UI thread with the latest report (at most once
    ## per message cycle, so reporting often is cheap).
    raw*: ptr CclProgressRaw
  ProgressHandler* = proc (value: int; text: string)
  ProgressBox = ref object
    fn: ProgressHandler
  BackgroundBox = ref object
    work: proc () {.gcsafe.}
    done: proc ()
  TaskbarState* = enum
    tsNone, tsIndeterminate, tsNormal, tsError, tsPaused

proc progressTrampoline(app: ptr CclAppRaw; value: int64; text: cstring; user: pointer) {.cdecl.} =
  try:
    cast[ProgressBox](user).fn(value.int, (if text == nil: "" else: $text))
  except Exception as e:
    stderr.writeLine "ccl: unhandled ", $e.name, " in a progress handler: ", e.msg

proc freeProgressBox(user: pointer) {.cdecl.} =
  GC_unref(cast[ProgressBox](user))

proc newProgress*(owner: Component | App; handler: ProgressHandler): Progress =
  ## `owner`: the app, or a component (in a handler).
  let b = ProgressBox(fn: handler)
  GC_ref(b)
  result.raw = ccl_progress_new(owner.raw, progressTrampoline, cast[pointer](b), freeProgressBox)
  if result.raw == nil:
    GC_unref(b)
    check(-11)

proc report*(p: Progress; value: int; text = "") =
  ## Any thread.
  discard ccl_progress_report(p.raw, value.int64, text.cstring)

proc free*(p: var Progress) =
  if p.raw != nil:
    ccl_progress_free(p.raw)
    p.raw = nil

proc workTrampoline(user: pointer) {.cdecl.} =
  try:
    cast[BackgroundBox](user).work()
  except Exception as e:
    stderr.writeLine "ccl: unhandled ", $e.name, " in background work: ", e.msg

proc doneTrampoline(app: ptr CclAppRaw; user: pointer) {.cdecl.} =
  let b = cast[BackgroundBox](user)
  try:
    if b.done != nil: b.done()
  except Exception as e:
    stderr.writeLine "ccl: unhandled ", $e.name, " after background work: ", e.msg
  GC_unref(b)

proc runInBackground*(owner: Component | App; work: proc () {.gcsafe.}; done: proc () = nil) =
  ## Runs `work` on a thread of its own, then `done` on the UI thread
  ## (`await Task.Run(..)`): the handler returns at once and the form stays
  ## responsive.  `work` must not touch components (report through a
  ## `Progress`); `done` puts the result on the form.
  let b = BackgroundBox(work: work, done: done)
  GC_ref(b)
  let r = ccl_run_background(owner.raw, workTrampoline, doneTrampoline, cast[pointer](b))
  if r < 0:
    GC_unref(b)
    check r

proc setTaskbarProgress*(form: Component; state: TaskbarState; completed = 0; total = 0) =
  ## Progress on the form's task bar button (Windows; elsewhere nothing).
  check ccl_set_taskbar_progress(form.raw, form.id, ord(state).int32, completed.uint64, total.uint64)
