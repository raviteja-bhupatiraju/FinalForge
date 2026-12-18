## node-nim: a native Node.js module written in Nim, through Node-API.
##
##   const addon = require('./index.js');
##   addon.wordCount('one two three')       // 3
##   addon.checksum(Buffer.from('abc'))     // FNV-1a of the bytes
##   addon.stats([1, 2, 3])                 // { count, mean, min, max }
##   new addon.Counter(10, 5).increment()   // 15
##
## `nimble build` compiles this module as a shared library (config.nims:
## --app:lib) named `node_nim.node`.  Each export is a `cdecl` proc Node calls
## with the environment and the call's arguments.  The rules of the
## border:
##
## * values are handles (`NapiValue`) read and made with napi_* calls;
##   strings are copied out as UTF-8, buffers are read in place;
## * a Nim exception never unwinds into Node: `jsCall` catches it and
##   throws the matching JavaScript exception (napi_throw_*) instead;
## * memory: Nim's strings and seqs are freed by Nim as usual; a Counter's
##   state is allocated by hand and owned by its JavaScript object
##   (`napi_wrap`): the garbage collector frees it through
##   `counterFinalize`.

import std/strutils
import napi

# ---- the border: errors, arguments, results ----------------------------------

type
  JsTypeError = object of CatchableError   ## thrown as a TypeError
  JsRangeError = object of CatchableError  ## thrown as a RangeError
  NapiFailure = object of CatchableError   ## a napi call failed (it may have thrown already)
  # Any other CatchableError (ValueError, ...) is thrown as an Error.

proc check(status: NapiStatus) =
  if status != napiOk:
    raise newException(NapiFailure, "a Node-API call failed")

template jsCall(env: NapiEnv; body: untyped): NapiValue =
  ## The result of `body`; when it raises, the matching JavaScript
  ## exception is made pending and the call returns nil, which
  ## JavaScript then sees as the exception.
  try:
    body
  except JsTypeError as e:
    discard napi_throw_type_error(env, nil, e.msg.cstring)
    nil
  except JsRangeError as e:
    discard napi_throw_range_error(env, nil, e.msg.cstring)
    nil
  except NapiFailure as e:
    var pending = false
    discard napi_is_exception_pending(env, pending)
    if not pending:
      discard napi_throw_error(env, nil, e.msg.cstring)
    nil
  except CatchableError as e:
    discard napi_throw_error(env, nil, e.msg.cstring)
    nil

proc args(env: NapiEnv; info: NapiCallbackInfo): tuple[argv: array[2, NapiValue], this: NapiValue] =
  ## The first two arguments of a call (missing ones are `undefined`) and `this`.
  var argc = csize_t(result.argv.len)
  check napi_get_cb_info(env, info, argc, result.argv[0].addr, result.this, nil)

proc typeOf(env: NapiEnv; value: NapiValue): NapiValueType =
  check napi_typeof(env, value, result)

proc stringArg(env: NapiEnv; value: NapiValue; message: string): string =
  ## A JavaScript string as a Nim string (UTF-8).  Node-API copies strings
  ## (they live in the JS heap and may move): first the length, then the
  ## bytes, into the string's own buffer (which has room for the final 0).
  if env.typeOf(value) != ntString:
    raise newException(JsTypeError, message)
  var len: csize_t
  check napi_get_value_string_utf8(env, value, nil, 0, len)
  result = newString(len)
  if len > 0:
    check napi_get_value_string_utf8(env, value, cast[cstring](result[0].addr), len + 1, len)

proc toJs(env: NapiEnv; x: float64): NapiValue =
  check napi_create_double(env, x, result)

proc toJs(env: NapiEnv; x: uint32): NapiValue =
  check napi_create_uint32(env, x, result)

proc toJs(env: NapiEnv; x: int64): NapiValue =
  check napi_create_int64(env, x, result)

proc undefinedValue(env: NapiEnv): NapiValue =
  check napi_get_undefined(env, result)

# ---- the module's logic: plain Nim, which knows nothing of Node ---------------

proc countWords*(text: string): uint32 =
  ## The number of whitespace-separated words of `text`.
  for _ in text.splitWhitespace():
    inc result

proc fnv1a*(bytes: openArray[byte]): uint32 =
  ## FNV-1a, 32 bits: a small, fast, non-cryptographic hash of bytes.
  result = 0x811c9dc5'u32
  for b in bytes:
    result = (result xor b) * 0x01000193'u32   # unsigned: wraps around

# ---- the exported functions ---------------------------------------------------

proc wordCount(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## wordCount(text: string): number
  jsCall env:
    let a = args(env, info)
    env.toJs(countWords(env.stringArg(a.argv[0], "wordCount expects a string")))

proc checksum(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## checksum(data: Buffer | Uint8Array | string): number (FNV-1a 32)
  jsCall env:
    const message = "checksum expects a Buffer, a Uint8Array or a string"
    let value = args(env, info).argv[0]
    var isTyped = false
    check napi_is_typedarray(env, value, isTyped)
    if isTyped:
      # A Buffer is a Uint8Array: its bytes are read in place, no copy.
      var kind: cint
      var len: csize_t
      var data: pointer
      check napi_get_typedarray_info(env, value, kind, len, data, nil, nil)
      if kind notin {1, 2}:   # Uint8Array, Uint8ClampedArray: a byte per element
        raise newException(JsTypeError, message)
      env.toJs(fnv1a(toOpenArray(cast[ptr UncheckedArray[byte]](data), 0, int(len) - 1)))
    else:
      # A string: hashed as its UTF-8 bytes.
      let text = env.stringArg(value, message)
      env.toJs(fnv1a(text.toOpenArrayByte(0, text.high)))

proc stats(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## stats(values: number[]): { count, mean, min, max }
  jsCall env:
    const message = "stats expects an array of numbers"
    let values = args(env, info).argv[0]
    var isArray = false
    check napi_is_array(env, values, isArray)
    if not isArray:
      raise newException(JsTypeError, message)
    var len: uint32
    check napi_get_array_length(env, values, len)
    if len == 0:
      raise newException(ValueError, "stats of an empty array")   # an Error
    var (sum, lo, hi) = (0.0, Inf, NegInf)
    for i in 0'u32 ..< len:
      var item: NapiValue
      check napi_get_element(env, values, i, item)
      if env.typeOf(item) != ntNumber:
        raise newException(JsTypeError, message)
      var x: float64
      check napi_get_value_double(env, item, x)
      sum += x
      lo = min(lo, x)
      hi = max(hi, x)
    # A plain object: { count, mean, min, max }.
    var obj: NapiValue
    check napi_create_object(env, obj)
    check napi_set_named_property(env, obj, "count", env.toJs(len))
    check napi_set_named_property(env, obj, "mean", env.toJs(sum / float64(len)))
    check napi_set_named_property(env, obj, "min", env.toJs(lo))
    check napi_set_named_property(env, obj, "max", env.toJs(hi))
    obj

# ---- a class: Counter ----------------------------------------------------------

type CounterState = object
  ## A Counter's native state: allocated by the constructor, owned by the
  ## JavaScript object (napi_wrap), freed by `counterFinalize`.
  value, start, step: int64

proc intArg(env: NapiEnv; value: NapiValue; default: int64): int64 =
  ## An optional integer argument: `default` when it is undefined.
  case env.typeOf(value)
  of ntUndefined: default
  of ntNumber:
    check napi_get_value_int64(env, value, result)
    result
  else: raise newException(JsTypeError, "Counter(start, step) takes numbers")

proc counterFinalize(env: NapiEnv; data, hint: pointer) {.cdecl.} =
  ## The garbage collector frees a Counter: its native state goes too.
  freeShared(cast[ptr CounterState](data))

proc counterNew(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## new Counter(start = 0, step = 1)
  jsCall env:
    var target: NapiValue
    if napi_get_new_target(env, info, target) != napiOk or target == nil:
      raise newException(JsTypeError, "Counter must be called with new")
    let a = args(env, info)
    let start = env.intArg(a.argv[0], 0)
    let step = env.intArg(a.argv[1], 1)
    if step == 0:
      raise newException(JsRangeError, "step must not be 0")
    let c = createShared(CounterState)
    c[] = CounterState(value: start, start: start, step: step)
    # From here the object owns `c`: the finalizer frees it.
    if napi_wrap(env, a.this, c, counterFinalize, nil, nil) != napiOk:
      freeShared(c)
      raise newException(NapiFailure, "Counter: napi_wrap failed")
    a.this

proc counterOf(env: NapiEnv; info: NapiCallbackInfo): ptr CounterState =
  ## The Counter behind `this` of a method call.
  var data: pointer
  if napi_unwrap(env, args(env, info).this, data) != napiOk or data == nil:
    raise newException(JsTypeError, "not a Counter")
  cast[ptr CounterState](data)

proc counterIncrement(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## counter.increment(): number (the new value)
  jsCall env:
    let c = counterOf(env, info)
    c.value = c.value +% c.step
    env.toJs(c.value)

proc counterReset(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## counter.reset(): back to the start value
  jsCall env:
    let c = counterOf(env, info)
    c.value = c.start
    env.undefinedValue()

proc counterValue(env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.} =
  ## counter.value (a getter)
  jsCall env:
    env.toJs(counterOf(env, info).value)

# ---- registration ----------------------------------------------------------------

proc exportFunction(env: NapiEnv; exports: NapiValue; name: string; cb: NapiCallback) =
  var f: NapiValue
  check napi_create_function(env, name.cstring, csize_t(name.len), cb, nil, f)
  check napi_set_named_property(env, exports, name.cstring, f)

proc napi_register_module_v1(env: NapiEnv; exports: NapiValue): NapiValue {.exportc, dynlib, cdecl.} =
  ## What `require()` calls when it loads the `.node` file: the module's
  ## exports are filled in here.
  jsCall env:
    env.exportFunction(exports, "wordCount", wordCount)
    env.exportFunction(exports, "checksum", checksum)
    env.exportFunction(exports, "stats", stats)
    var props = [
      NapiPropertyDescriptor(utf8name: "increment", meth: counterIncrement),
      NapiPropertyDescriptor(utf8name: "reset", meth: counterReset),
      NapiPropertyDescriptor(utf8name: "value", getter: counterValue),
    ]
    var class: NapiValue
    check napi_define_class(env, "Counter", 7, counterNew, nil, csize_t(props.len), props[0].addr, class)
    check napi_set_named_property(env, exports, "Counter", class)
    exports

proc node_api_module_get_api_version_v1(): int32 {.exportc, dynlib, cdecl.} =
  ## The Node-API version the addon needs (8: Node 12.22 and later).
  8
