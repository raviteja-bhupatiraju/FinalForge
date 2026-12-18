## A Python module written in Nim with nimpy: `import python_nim`.
##
## `nimble build` compiles this file to a shared library named as Python
## expects (python_nim.so; python_nim.pyd on Windows) and nimpy writes the
## `PyInit_python_nim` entry point.  What `{.exportpy.}` marks is what Python
## sees; nimpy converts the arguments and results (str <-> string, list
## <-> seq, dict <-> object, int, float) and turns a Nim exception into a
## Python one.  It loads the Python API from the interpreter that imports
## the module, so one build works with every Python 3.
##
## tests/test_module.py tests it with pytest (`nimble test`).

import nimpy
import nimpy/[py_lib, py_types, raw_buffers]

# ---- errors -------------------------------------------------------------------
#
# A Nim exception that escapes an exported proc reaches Python as
# `nimpy.<NimName>` (a subclass of Exception), with its message.  For a
# real ValueError or TypeError, set CPython's error indicator and return
# NULL (nil), which is how every C function of Python says "it failed":
# the proc returns a raw PPyObject for that.

template capi: PyLib =
  ## The CPython functions and exception classes nimpy loaded.
  py_lib.pyLib

proc pyError(kind: PPyObject; msg: string): PPyObject =
  ## Sets the Python exception `kind` (capi.PyExc_ValueError, ...) and
  ## returns nil: Python raises it when the call returns.
  capi.PyErr_SetString(kind, msg.cstring)
  nil

# ---- functions ------------------------------------------------------------------

proc word_count(text: string): int {.exportpy.} =
  ## How many words (runs of non-blanks) `text` has.  nimpy copied the
  ## str into a Nim string (UTF-8); a non-str argument is a TypeError.
  var inWord = false
  for c in text:
    if c in {' ', '\t', '\n', '\r', '\v', '\f'}:
      inWord = false
    elif not inWord:
      inWord = true
      inc result

proc fnv1a(data: openArray[byte]): uint32 =
  ## FNV-1a, 32 bits.
  result = 2166136261'u32
  for b in data:
    result = (result xor b) * 16777619'u32

proc checksum(data: PyObject): PPyObject {.exportpy.} =
  ## FNV-1a of `data`: bytes, bytearray, memoryview or anything with the
  ## buffer protocol is read where it is (no copy); a str is hashed as
  ## UTF-8.  Anything else is a TypeError.
  if pyBuiltinsModule().isinstance(data, pyBuiltinsModule().str).to(bool):
    let s = data.to(string)
    return nimValueToPy(fnv1a(s.toOpenArrayByte(0, s.high)))
  var view: RawPyBuffer
  try:
    data.getBuffer(view, PyBUF_SIMPLE)
  except Exception:   # nimpy turned the Python error into a Nim one
    return pyError(capi.PyExc_TypeError, "checksum() takes bytes or str")
  # The view pins the object's memory until it is released.
  defer: view.release()
  let bytes = cast[ptr UncheckedArray[byte]](view.buf)
  nimValueToPy(fnv1a(bytes.toOpenArray(0, view.len.int - 1)))

type Stats = object
  ## Returned as a dict: nimpy makes one key per field.
  count: int
  mean, min, max: float

proc stats(values: seq[float]): PPyObject {.exportpy.} =
  ## {count, mean, min, max} of a list of numbers.  A non-number in it is
  ## a TypeError (nimpy's conversion); an empty list a ValueError (ours).
  if values.len == 0:
    return pyError(capi.PyExc_ValueError, "stats of an empty list")
  var s = Stats(count: values.len, min: values[0], max: values[0])
  var sum = 0.0
  for v in values:
    sum += v
    s.min = min(s.min, v)
    s.max = max(s.max, v)
  s.mean = sum / values.len.float
  nimValueToPy(s)

# ---- a class ----------------------------------------------------------------------
#
# A `ref object of PyNimObjectExperimental` is a Python class: Python owns
# the object (its reference count) and nimpy keeps the Nim side alive as
# long as Python holds it.  Procs whose first parameter is `self: Counter`
# are its methods, `initCounter` is `__init__` and `$` is `__repr__`.
# nimpy has no properties, so `value` is a method here, and an exception in
# `__init__` reaches Python as a TypeError (the C API version, the Zig
# template, shows both done by hand).

type Counter = ref object of PyNimObjectExperimental
  current, start, step: int

proc initCounter(self: Counter; start: int = 0; step: int = 1) {.exportpy.} =
  ## Counter(start=0, step=1); step 0 is an error.
  if step == 0:
    raise newException(ValueError, "step must not be 0")
  self.current = start
  self.start = start
  self.step = step

proc increment(self: Counter): int {.exportpy.} =
  ## Adds the step; the new value.
  self.current += self.step
  self.current

proc reset(self: Counter) {.exportpy.} =
  ## Back to the start value.
  self.current = self.start

proc value(self: Counter): int {.exportpy.} =
  ## The current value.
  self.current

proc `$`(self: Counter): string {.exportpy.} =
  "Counter(value=" & $self.current & ", step=" & $self.step & ")"
