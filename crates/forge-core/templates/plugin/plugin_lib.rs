//! A plugin for $NAME: a dynamic library that exports the functions of
//! the plugin interface (see the host's src/main.rs).

use std::ffi::{CStr, CString, c_char, c_void};

/// The host's function that takes the plugin's output.
type EmitFn = unsafe extern "C" fn(ctx: *mut c_void, text: *const c_char);

/// The interface version this plugin was made for.
#[unsafe(no_mangle)]
pub extern "C" fn plugin_abi() -> u32 {
    1
}

/// The plugin's name.
#[unsafe(no_mangle)]
pub extern "C" fn plugin_name() -> *const c_char {
    c"greeter".as_ptr()
}

/// Greets `input`, through `emit`.
///
/// # Safety
/// `input` is NULL or a C string; `emit` and `ctx` come from the host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn plugin_run(input: *const c_char, emit: EmitFn, ctx: *mut c_void) {
    let name = if input.is_null() { "nobody".into() } else { unsafe { CStr::from_ptr(input) }.to_string_lossy() };
    let text = format!("Hello, {name}! ({} letters)", name.chars().filter(|c| c.is_alphabetic()).count());
    let text = CString::new(text).unwrap_or_default();
    unsafe { emit(ctx, text.as_ptr()) };
}
