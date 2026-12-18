# node-nim

A native Node.js module written in **Nim**, through **Node-API** (N-API),
Node's stable C interface for addons.  No node-gyp, no C headers, no npm
dependencies: `src/napi.nim` declares the few Node-API functions the
addon calls, and `nimble build` makes the `.node` file.

    nimble build -d:release   # node_nim.node (F9 in Final Forge runs nimble build)
    nimble test               # builds it, then node --test tests/addon.test.mjs
    npm test                  # the same

Then, in JavaScript:

    const addon = require('./index.js');
    addon.wordCount('one two three');            // 3
    addon.checksum(Buffer.from('abc'));          // 440920331 (FNV-1a)
    addon.stats([1, 2, 3, 6]);                   // { count: 4, mean: 3, min: 1, max: 6 }
    const c = new addon.Counter(10, 5);
    c.increment();                               // 15
    c.value;                                     // 15

## How it works

* **Building.**  `config.nims` compiles the module as a shared library
  (`--app:lib`), and the `.nimble` file's `namedBin` names it
  `node_nim.node`.  Nim's runtime initializes itself when the library is
  loaded (a constructor function; `DllMain` on Windows).
* **Loading.**  `require()` opens the library and calls its
  `napi_register_module_v1(env, exports)` (`exportc, dynlib`), which adds
  the functions and the `Counter` class to `exports`.
* **Linking.**  The `napi_*` procs are `importc` without a header: Nim
  declares them itself, and they stay undefined in the library; the
  dynamic loader binds them to the node executable's when the addon is
  loaded.
* **Values.**  JavaScript values are handles (`NapiValue`), valid until
  the call returns: Node opens a *handle scope* around each call into
  the addon.
* **Strings and buffers.**  A string is *copied* into a Nim string (first
  its length, then the bytes), because it lives in the JavaScript heap,
  which may move it.  A `Buffer` or `Uint8Array` is read *in place*:
  `napi_get_typedarray_info` gives a pointer to its bytes, which
  `toOpenArray` makes an `openArray[byte]` without copying.
* **Errors.**  A Nim exception must never unwind into Node.  Every
  exported proc runs in `jsCall`, which catches it and throws the
  matching JavaScript exception: `JsTypeError` a TypeError,
  `JsRangeError` a RangeError, anything else (`ValueError`, ...) an Error
  with the same message.
* **Objects and ownership.**  `new Counter()` allocates the counter's
  state by hand (`createShared`) and gives it to the JavaScript object
  with `napi_wrap`.  The object owns it from then on: when the garbage
  collector frees the object it calls `counterFinalize`, which frees the
  state.  Methods find it again with `napi_unwrap`.

## Windows

Windows resolves every symbol when the library is linked, so the addon
links an import library for node.exe.  `config.nims` makes one from the
functions `src/napi.nim` declares (with MinGW's `dlltool`, which comes with
gcc), so `nimble build` and `nimble test` just work.  To link Node's own
`node.lib` instead (from
`https://nodejs.org/dist/<your node version>/win-x64/node.lib`):

    nimble build -d:release -d:nodeLib=C:/path/to/node.lib

The library is then `node_nim.node` too (the name comes from `namedBin`).

## The same in Rust

**File > New Items... > Templates > Node.js Native Addon (napi-rs)** is
this addon in Rust, where napi-rs writes the border from `#[napi]`
attributes; the Zig version is **Zig: Node.js Addon (N-API)**.
