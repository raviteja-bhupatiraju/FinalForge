//! A Lua module written in Rust with mlua: `local m = require("lua_rust")`.
//! tests/test.lua tests it (`cargo test` runs it with a Lua 5.4; with
//! `--no-default-features --features lua55`, a Lua 5.5).
//!
//! Lua calls a module's `luaopen_lua_rust` when it is required, and that
//! returns the module's table; `#[mlua::lua_module]` writes it from the
//! function below.  mlua does the Lua stack for us: arguments arrive as
//! Rust values (`LuaString`, `LuaTable`, `Option<i64>`), what a function
//! returns is pushed back, and an `Err` becomes a Lua error that `pcall`
//! catches.  A panic or an error never unwinds through Lua's C code: mlua
//! catches it at the boundary.

use mlua::prelude::*;

/// How many words `text` has (separated by white space).  A Lua string is
/// a byte buffer: `as_bytes` borrows it, nothing is copied.
fn word_count(_: &Lua, text: LuaString) -> LuaResult<usize> {
    let bytes = text.as_bytes();
    Ok(bytes.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty()).count())
}

/// The FNV-1a hash (32 bits) of the string's bytes.
fn checksum(_: &Lua, data: LuaString) -> LuaResult<u32> {
    let bytes = data.as_bytes();
    Ok(bytes.iter().fold(0x811c_9dc5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193)))
}

/// `stats({1, 2, 3})`: a table of count, mean, min and max; a Lua error
/// when the table is empty or holds something that is not a number.
fn stats(lua: &Lua, values: LuaTable) -> LuaResult<LuaTable> {
    let n = values.raw_len();
    if n == 0 {
        return Err(LuaError::runtime("stats of an empty table"));
    }
    let (mut sum, mut min, mut max) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
    for i in 1..=n {
        let value: LuaValue = values.raw_get(i)?;
        // Numbers, and strings that read as numbers, as Lua's arithmetic does.
        let Some(x) = lua.coerce_number(value)? else {
            return Err(LuaError::runtime(format!("stats: element {i} is not a number")));
        };
        sum += x;
        min = min.min(x);
        max = max.max(x);
    }
    let result = lua.create_table()?;
    result.set("count", n)?;
    result.set("mean", sum / n as f64)?;
    result.set("min", min)?;
    result.set("max", max)?;
    Ok(result)
}

/// A counter: a Rust value Lua holds as a userdata.  Lua owns it; mlua
/// gives it a metatable with the methods below and a `__gc` that drops it
/// when Lua collects it.
struct Counter {
    value: i64,
    start: i64,
    step: i64,
}

impl LuaUserData for Counter {
    fn add_methods<M: LuaUserDataMethods<Self>>(methods: &mut M) {
        // `c:increment()`: adds the step; the new value.
        methods.add_method_mut("increment", |_, this, ()| {
            this.value += this.step;
            Ok(this.value)
        });
        // `c:reset()`: back to the start value.
        methods.add_method_mut("reset", |_, this, ()| {
            this.value = this.start;
            Ok(())
        });
        // `c:value()`: the current value.
        methods.add_method("value", |_, this, ()| Ok(this.value));
        // `tostring(c)`.
        methods.add_meta_method(LuaMetaMethod::ToString, |_, this, ()| Ok(format!("Counter(value={}, step={})", this.value, this.step)));
    }
}

/// `Counter(start, step)` (0 and 1 when left out); a Lua error when step
/// is 0.
fn new_counter(_: &Lua, (start, step): (Option<i64>, Option<i64>)) -> LuaResult<Counter> {
    let (start, step) = (start.unwrap_or(0), step.unwrap_or(1));
    if step == 0 {
        return Err(LuaError::runtime("step must not be 0"));
    }
    Ok(Counter { value: start, start, step })
}

/// The module's table: what `require("lua_rust")` returns.
#[mlua::lua_module]
fn lua_rust(lua: &Lua) -> LuaResult<LuaTable> {
    let exports = lua.create_table()?;
    exports.set("word_count", lua.create_function(word_count)?)?;
    exports.set("checksum", lua.create_function(checksum)?)?;
    exports.set("stats", lua.create_function(stats)?)?;
    exports.set("Counter", lua.create_function(new_counter)?)?;
    Ok(exports)
}
