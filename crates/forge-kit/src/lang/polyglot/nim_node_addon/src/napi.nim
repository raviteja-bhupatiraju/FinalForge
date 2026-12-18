## The part of Node-API (N-API) the addon uses, declared by hand: no
## headers and no node-gyp.  These functions are not in any library the
## addon links: the node executable exports them, and the dynamic loader
## finds them there when `require()` loads the `.node` file (on Windows
## the addon links node.lib, an import library for node.exe; see the
## README).
##
## Node-API is a stable C ABI: an addon built once loads in every later
## Node version.  Every function returns a status (`napiOk` is 0); values
## are opaque `NapiValue` handles, valid until the callback returns (Node
## opens a handle scope around each call into the addon).

type
  NapiEnv* = pointer           ## the environment of a call (the JS realm)
  NapiValue* = pointer         ## a JavaScript value (a handle; the GC owns the value)
  NapiCallbackInfo* = pointer  ## what a callback was called with
  NapiRef* = pointer           ## keeps a value alive across calls (not used here)
  NapiStatus* = cint
  NapiCallback* = proc (env: NapiEnv; info: NapiCallbackInfo): NapiValue {.cdecl.}
    ## A function JavaScript calls.
  NapiFinalize* = proc (env: NapiEnv; data, hint: pointer) {.cdecl.}
    ## Called when the GC frees an object that wraps native data.
  NapiValueType* {.size: sizeof(cint).} = enum
    ## `typeof`, as `napi_typeof` answers it.
    ntUndefined, ntNull, ntBoolean, ntNumber, ntString, ntSymbol, ntObject, ntFunction, ntExternal, ntBigint
  NapiPropertyDescriptor* = object
    ## A method, getter or value of a class (`napi_define_class`).
    utf8name*: cstring
    name*: NapiValue
    meth*, getter*, setter*: NapiCallback
    value*: NapiValue
    attributes*: cint
    data*: pointer

const napiOk* = NapiStatus(0)

when defined(windows):
  # Windows resolves every symbol at link time: the addon links node.lib,
  # the import library of node.exe (nimble build -d:nodeLib=C:/path/node.lib).
  const nodeLib {.strdefine.} = ""
  when nodeLib.len > 0:
    {.passL: nodeLib.}

{.push importc, cdecl.}
proc napi_create_function*(env: NapiEnv; name: cstring; len: csize_t; cb: NapiCallback; data: pointer; res: var NapiValue): NapiStatus
proc napi_set_named_property*(env: NapiEnv; obj: NapiValue; name: cstring; value: NapiValue): NapiStatus
proc napi_get_cb_info*(env: NapiEnv; info: NapiCallbackInfo; argc: var csize_t; argv: ptr NapiValue; this: var NapiValue; data: ptr pointer): NapiStatus
proc napi_get_new_target*(env: NapiEnv; info: NapiCallbackInfo; res: var NapiValue): NapiStatus
proc napi_typeof*(env: NapiEnv; value: NapiValue; res: var NapiValueType): NapiStatus
proc napi_get_undefined*(env: NapiEnv; res: var NapiValue): NapiStatus
proc napi_get_value_string_utf8*(env: NapiEnv; value: NapiValue; buf: cstring; bufsize: csize_t; res: var csize_t): NapiStatus
proc napi_get_value_double*(env: NapiEnv; value: NapiValue; res: var float64): NapiStatus
proc napi_get_value_int64*(env: NapiEnv; value: NapiValue; res: var int64): NapiStatus
proc napi_create_double*(env: NapiEnv; value: float64; res: var NapiValue): NapiStatus
proc napi_create_uint32*(env: NapiEnv; value: uint32; res: var NapiValue): NapiStatus
proc napi_create_int64*(env: NapiEnv; value: int64; res: var NapiValue): NapiStatus
proc napi_create_object*(env: NapiEnv; res: var NapiValue): NapiStatus
proc napi_is_array*(env: NapiEnv; value: NapiValue; res: var bool): NapiStatus
proc napi_get_array_length*(env: NapiEnv; value: NapiValue; res: var uint32): NapiStatus
proc napi_get_element*(env: NapiEnv; obj: NapiValue; index: uint32; res: var NapiValue): NapiStatus
proc napi_is_typedarray*(env: NapiEnv; value: NapiValue; res: var bool): NapiStatus
proc napi_get_typedarray_info*(env: NapiEnv; value: NapiValue; kind: var cint; length: var csize_t; data: var pointer; arraybuffer: ptr NapiValue; byteOffset: ptr csize_t): NapiStatus
proc napi_throw_error*(env: NapiEnv; code, msg: cstring): NapiStatus
proc napi_throw_type_error*(env: NapiEnv; code, msg: cstring): NapiStatus
proc napi_throw_range_error*(env: NapiEnv; code, msg: cstring): NapiStatus
proc napi_is_exception_pending*(env: NapiEnv; res: var bool): NapiStatus
proc napi_define_class*(env: NapiEnv; name: cstring; len: csize_t; constructor: NapiCallback; data: pointer; count: csize_t; props: ptr NapiPropertyDescriptor; res: var NapiValue): NapiStatus
proc napi_wrap*(env: NapiEnv; obj: NapiValue; native: pointer; finalize: NapiFinalize; hint: pointer; res: ptr NapiRef): NapiStatus
proc napi_unwrap*(env: NapiEnv; obj: NapiValue; res: var pointer): NapiStatus
{.pop.}
