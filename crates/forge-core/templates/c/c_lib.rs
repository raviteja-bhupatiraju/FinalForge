//! A dynamic library with a C interface: `#[unsafe(no_mangle)] pub
//! extern "C"` functions keep their names and use the C calling
//! convention, so any language with a C FFI can call them.

use std::ffi::{CStr, CString, c_char};

/// Adds two numbers.
#[unsafe(no_mangle)]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}

/// A greeting for `name` (UTF-8, NUL-terminated); free it with
/// `free_string`.  NULL when `name` is NULL.
///
/// # Safety
/// `name` is NULL or a valid NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn greeting(name: *const c_char) -> *mut c_char {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
    CString::new(format!("Hello, {name}!")).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Frees a string this library returned.
///
/// # Safety
/// `s` is NULL or came from this library, and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_string(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
