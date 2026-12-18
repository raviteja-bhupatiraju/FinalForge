# node-zig

A native Node.js module written in **Zig**, through **Node-API**
(N-API), Node's stable C interface for addons.  No node-gyp, no C
headers, no npm dependencies: `src/napi.zig` declares the few Node-API
functions the addon calls, and `zig build` makes the `.node` file.

    zig build -Doptimize=ReleaseFast   # zig-out/lib/node_zig.node
    zig build test            # builds it, then node --test test/addon.test.mjs
    zig build unit            # the Zig tests of src/logic.zig (no Node)
    npm test                  # the same as zig build test

Then, in JavaScript:

    const addon = require('./index.js');
    addon.wordCount('one two three');            // 3
    addon.checksum(Buffer.from('abc'));          // 440920331 (FNV-1a)
    addon.stats([1, 2, 3, 6]);                   // { count: 4, mean: 3, min: 1, max: 6 }
    const c = new addon.Counter(10, 5);
    c.increment();                               // 15
    c.value;                                     // 15

## How it works

* **Loading.**  A `.node` file is a shared library.  `require()` opens it
  and calls its `napi_register_module_v1(env, exports)`, which adds the
  functions and the `Counter` class to `exports`.
* **Linking.**  The `napi_*` functions live in the node executable, so the
  library is linked with them undefined (`linker_allow_shlib_undefined`);
  the dynamic loader binds them to node's when the addon is loaded.
* **Values.**  JavaScript values are handles (`napi.Value`), valid until
  the call returns: Node opens a *handle scope* around each call into
  the addon.  They are read and made with `napi_get_value_*` and
  `napi_create_*`.
* **Strings and buffers.**  A string is *copied* out as UTF-8 (first its
  length, then the bytes), because it lives in the JavaScript heap, which
  may move it.  A `Buffer` or `Uint8Array` is read *in place*:
  `napi_get_typedarray_info` gives a pointer to its bytes, valid while
  the call runs.
* **Errors.**  A Zig error never crosses into JavaScript.  `throws` turns
  it into a pending JavaScript exception (`napi_throw_type_error`,
  `napi_throw_range_error`, `napi_throw_error`) and the function returns
  null; JavaScript sees the exception.
* **Objects and ownership.**  `new Counter()` allocates the counter's
  native state and gives it to the JavaScript object with `napi_wrap`.
  The object owns it from then on: when the garbage collector frees the
  object it calls `counterFinalize`, which frees the state.  Methods find
  it again with `napi_unwrap`.
* **Logic apart.**  `src/logic.zig` knows nothing of Node, so it is
  tested with `zig build unit`; `src/addon.zig` is only the border.

## Windows

Windows resolves every symbol when the library is linked, so the addon
links an import library for node.exe.  `build.zig` makes one from the
functions `src/napi.zig` declares (with `zig dlltool`), so `zig build` and
`zig build test` just work.  To link Node's own `node.lib` instead (from
`https://nodejs.org/dist/<your node version>/win-x64/node.lib`):

    zig build -Doptimize=ReleaseFast -Dnode-lib=C:/path/to/node.lib

## The same in Rust

**File > New Items... > Templates > Node.js Native Addon (napi-rs)** is
this addon in Rust, where napi-rs writes the border from `#[napi]`
attributes; the Nim version is **Nim: Node.js Addon (N-API)**.
