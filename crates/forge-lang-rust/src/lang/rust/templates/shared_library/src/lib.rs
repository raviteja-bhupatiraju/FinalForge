//! $NAME: a shared library with a C ABI (`include/$ID.h` is its header).
//!
//! Every exported function is `#[unsafe(no_mangle)] pub extern "C"`, prefixed `$ID_`, and runs inside
//! [`guard`]: a Rust panic that unwound into a C caller would be undefined behavior, so it becomes an
//! error value instead.

use std::borrow::Cow;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI64, Ordering};

/// Runs `f`; if it panics, returns `fallback`.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// The bytes a C caller passed; a null pointer or a zero length is the empty slice.
///
/// # Safety
/// A non-null `data` must point to `len` readable bytes that outlive the returned slice.
unsafe fn bytes<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() || len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }
    }
}

/// Adler-32 (RFC 1950): two running sums modulo 65521, reduced once per 5552 bytes (the most that fit in a `u32`).
fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        (a, b) = (a % MOD, b % MOD);
    }
    (b << 16) | a
}

/// The words of `text`: runs of bytes that are not ASCII whitespace.
fn count_words(text: &[u8]) -> usize {
    text.split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .count()
}

/// Minimum, maximum and mean of numbers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

/// The statistics of a non-empty slice.
fn summarize(values: &[f64]) -> Stats {
    let first = values[0];
    let (min, max, sum) = values
        .iter()
        .fold((first, first, 0.0), |(lo, hi, sum), &v| (lo.min(v), hi.max(v), sum + v));
    Stats { min, max, mean: sum / values.len() as f64 }
}

/// A counter behind an opaque pointer; atomic, so one handle may be shared between threads.
pub struct Counter(AtomicI64);

#[unsafe(no_mangle)]
pub extern "C" fn $ID_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn $ID_add(a: i64, b: i64) -> i64 {
    a.wrapping_add(b)
}

#[unsafe(no_mangle)]
pub extern "C" fn $ID_fib(n: u32) -> u64 {
    (0..n).fold((0u64, 1u64), |(a, b), _| (b, a.wrapping_add(b))).0
}

/// # Safety
/// `data` is null or points to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_checksum(data: *const u8, len: usize) -> u32 {
    guard(0, || adler32(unsafe { bytes(data, len) }))
}

/// # Safety
/// `utf8` is null or points to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_word_count(utf8: *const u8, len: usize) -> usize {
    guard(0, || count_words(unsafe { bytes(utf8.cast(), len) }))
}

/// # Safety
/// `values` is null or points to `count` readable doubles; `out` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_stats(values: *const f64, count: usize, out: *mut Stats) -> i32 {
    guard(3, || {
        if out.is_null() {
            return 2;
        }
        if count == 0 {
            return 1;
        }
        if values.is_null() {
            return 2;
        }
        unsafe { *out = summarize(std::slice::from_raw_parts(values, count)) };
        0
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn $ID_counter_new(start: i64) -> *mut Counter {
    guard(null_mut(), || Box::into_raw(Box::new(Counter(AtomicI64::new(start)))))
}

/// # Safety
/// `counter` is null or came from `$ID_counter_new` and was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_counter_next(counter: *mut Counter) -> i64 {
    guard(0, || {
        unsafe { counter.as_ref() }.map_or(0, |c| c.0.fetch_add(1, Ordering::Relaxed))
    })
}

/// # Safety
/// `counter` is null or came from `$ID_counter_new` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_counter_free(counter: *mut Counter) {
    if !counter.is_null() {
        drop(unsafe { Box::from_raw(counter) });
    }
}

/// # Safety
/// `name` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_greet(name: *const c_char) -> *mut c_char {
    guard(null_mut(), || {
        let name = if name.is_null() {
            Cow::Borrowed("world")
        } else {
            unsafe { CStr::from_ptr(name) }.to_string_lossy()
        };
        CString::new(format!("Hello, {name}!")).map_or(null_mut(), CString::into_raw)
    })
}

/// # Safety
/// `s` is null or came from `$ID_greet` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn $ID_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
