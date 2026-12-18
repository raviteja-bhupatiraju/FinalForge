// Lesson 27: unsafe Rust and FFI
//
// Safe Rust guarantees memory safety: no dangling pointers, no data races,
// no out-of-bounds access.  But some correct programs cannot be proven safe
// by the compiler: talking to hardware, calling C libraries, implementing
// Vec itself.  For those there is `unsafe`.
//
// `unsafe { ... }` does NOT turn off the borrow checker or type checking.
// It unlocks exactly five extra abilities ("superpowers"):
//   1. dereference a raw pointer (*const T, *mut T),
//   2. call an `unsafe fn` (including foreign C functions),
//   3. access or modify a mutable static (`static mut`),
//   4. implement an `unsafe trait` (like Send / Sync by hand),
//   5. access fields of a `union`.
//
// Writing `unsafe` is a PROMISE: "I, the programmer, have checked the rules
// the compiler cannot check here."  If the promise is wrong, the result is
// undefined behavior (UB): the program may crash, corrupt data, or appear to
// work until the optimizer changes its mind.  Good practice:
//   * keep unsafe blocks tiny,
//   * wrap them in a SAFE function whose API cannot be misused (std's Vec,
//     String, split_at_mut all do this),
//   * write a `// SAFETY:` comment explaining why each block is sound,
//   * document `unsafe fn` with a `# Safety` section listing the caller's
//     obligations,
//   * test with Miri (`cargo +nightly miri test`), an interpreter that
//     detects most UB.
//
// FFI (foreign function interface) lets Rust call C and C call Rust, using
// the C calling convention (`extern "C"`).  Rust's standard library already
// links the C runtime (on Windows, the UCRT), so functions like `abs`,
// `strlen` and `qsort` are available without any extra setup.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

// ---------------------------------------------------------------------------
// Raw pointers
// ---------------------------------------------------------------------------

fn raw_pointers() -> (i32, i32) {
    let mut x = 10;
    // Creating raw pointers is safe; `&raw const` / `&raw mut` make them
    // directly (older code writes `&x as *const i32` or `addr_of!(x)`).
    let p: *const i32 = &raw const x;
    let q: *mut i32 = &raw mut x;
    // Raw pointers can be null, dangling or unaligned; nothing is tracked.
    // Dereferencing one is therefore unsafe.
    // SAFETY: `q` points to the live local `x`; no references to `x` are
    // in use while we write through it.
    unsafe {
        *q += 5;
    }
    // SAFETY: as above; reading through `p` after the write is fine.
    let read = unsafe { *p };
    // (`{:p}` would print the address; it changes every run, so we skip it.)
    println!("x via raw pointer: {read}, is null: {}", p.is_null());

    // Pointer arithmetic: `add(n)` moves by n ELEMENTS.
    let arr = [1, 2, 3, 4];
    let base = arr.as_ptr();
    // SAFETY: index 3 is inside the 4-element array.
    let last = unsafe { *base.add(3) };
    println!("arr[3] via pointer arithmetic: {last}");
    (read, last)
}

// ---------------------------------------------------------------------------
// unsafe fn and building a safe abstraction
// ---------------------------------------------------------------------------

/// Returns the element at `i` without a bounds check.
///
/// # Safety
///
/// `i` must be less than `v.len()`.
unsafe fn get_unchecked_demo(v: &[u32], i: usize) -> u32 {
    // Since edition 2024 the body of an unsafe fn is NOT automatically an
    // unsafe block (lint `unsafe_op_in_unsafe_fn`): each unsafe operation
    // still needs its own block and SAFETY comment.
    // SAFETY: the caller promised i < v.len().
    unsafe { *v.as_ptr().add(i) }
}

// The borrow checker rejects two `&mut` into one slice, even when they cover
// disjoint halves, because it does not reason about indices:
//     let a = &mut v[..mid]; let b = &mut v[mid..];   // error: two &mut of v
// std's `split_at_mut` solves this with a little unsafe code behind a safe
// API.  Here is the same idea:
fn my_split_at_mut(v: &mut [i32], mid: usize) -> (&mut [i32], &mut [i32]) {
    let len = v.len();
    assert!(mid <= len, "mid out of range"); // the check that makes it sound
    let p = v.as_mut_ptr();
    // SAFETY: [0, mid) and [mid, len) do not overlap and both lie inside
    // the original slice, which stays borrowed for the returned lifetime.
    unsafe { (std::slice::from_raw_parts_mut(p, mid), std::slice::from_raw_parts_mut(p.add(mid), len - mid)) }
}

// ---------------------------------------------------------------------------
// Calling C: unsafe extern blocks (edition 2024)
// ---------------------------------------------------------------------------

// Declarations of C functions.  Since edition 2024 the block itself must be
// written `unsafe extern`, because by writing it YOU vouch that these
// signatures match the real C functions (a wrong signature is UB).  Items
// marked `safe` can then be called without an unsafe block; the rest stay
// `unsafe` to call.
unsafe extern "C" {
    /// int abs(int): fine to call with any int, so we mark it safe.
    safe fn abs(x: c_int) -> c_int;
    /// size_t strlen(const char *s): `s` must point to a NUL-terminated
    /// string, which the compiler cannot check, so it stays unsafe.
    fn strlen(s: *const c_char) -> usize;
    /// void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *));
    fn qsort(base: *mut c_void, n: usize, size: usize, cmp: extern "C" fn(*const c_void, *const c_void) -> c_int);
}

// A Rust function with the C calling convention, usable as a C callback.
extern "C" fn compare_i32(a: *const c_void, b: *const c_void) -> c_int {
    // SAFETY: qsort passes pointers to elements of our i32 array.
    let (a, b) = unsafe { (*(a as *const i32), *(b as *const i32)) };
    a.cmp(&b) as c_int
}

fn c_sort(v: &mut [i32]) {
    // SAFETY: base/len/size describe exactly the slice; the comparator
    // matches the element type.
    unsafe { qsort(v.as_mut_ptr().cast(), v.len(), size_of::<i32>(), compare_i32) }
}

// ---------------------------------------------------------------------------
// Exposing Rust to C
// ---------------------------------------------------------------------------

// `extern "C"` gives the C calling convention; `#[unsafe(no_mangle)]` keeps
// the symbol name exactly `tour_add` so C code can link to it:
//     int32_t tour_add(int32_t a, int32_t b);      // in a C header
// Since edition 2024 `no_mangle`, `export_name` and `link_section` are
// UNSAFE ATTRIBUTES and must be wrapped in `unsafe(...)`: two exported
// symbols with the same name would clash, which the compiler cannot rule out.
// (Building a library for C uses crate-type = ["cdylib"] or ["staticlib"].)
#[unsafe(no_mangle)]
pub extern "C" fn tour_add(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}

// ---------------------------------------------------------------------------
// C strings: CString and CStr
// ---------------------------------------------------------------------------
//
// Rust strings know their length and may contain '\0'; C strings end at the
// first '\0'.  Convert explicitly:
//   CString  owned, NUL-terminated (Rust -> C); `CString::new` fails if the
//            text contains an interior NUL.
//   CStr     borrowed view of a C string (C -> Rust); `to_str()` checks UTF-8.
//   c"text"  a C string literal of type &'static CStr (Rust 1.77+).

fn c_strings() -> (usize, String, bool) {
    let owned = CString::new("hello, C").expect("no interior NUL");
    // SAFETY: `owned` is NUL-terminated and alive during the call.
    let n = unsafe { strlen(owned.as_ptr()) };
    let lit: &CStr = c"literal";
    // SAFETY: a CStr literal is NUL-terminated.
    let m = unsafe { strlen(lit.as_ptr()) };
    // From a raw C pointer back to Rust text:
    // SAFETY: the pointer comes from a valid CString that is still alive.
    let back = unsafe { CStr::from_ptr(owned.as_ptr()) }.to_str().unwrap_or("?").to_string();
    let rejected = CString::new("bad\0string").is_err();
    println!("strlen(\"hello, C\") = {n}, strlen(c\"literal\") = {m}");
    println!("CStr back to Rust: {back:?}; CString with interior NUL rejected: {rejected}");
    (n, back, rejected)
}

// ---------------------------------------------------------------------------
// static mut, and why 2024 denies references to it
// ---------------------------------------------------------------------------

// Mutable globals are unsafe: any thread could write while another reads.
// Edition 2024 also DENIES creating references to a `static mut`
// (`&COUNTER`, or calling a `&self` method on it): a reference promises
// nothing else changes the value while it lives, which is nearly impossible
// to guarantee for a global.  Use raw pointers (`&raw const COUNTER`,
// `addr_of!`) or plain copies instead, and better still, avoid `static mut`
// entirely: an AtomicU32, Mutex or OnceLock (lesson 23/24) is safe.
static mut COUNTER: u32 = 0;

fn bump_counter() -> u32 {
    // SAFETY: single-threaded demo; no references to COUNTER exist.
    unsafe {
        COUNTER += 1; // reading/writing by value is allowed
        let p = &raw const COUNTER; // a raw pointer, not a reference: allowed
        *p
    }
    // let r = unsafe { &COUNTER };  // error in 2024: shared reference to mutable static
}

// ---------------------------------------------------------------------------
// Unions
// ---------------------------------------------------------------------------

// A union stores ONE of its fields in shared memory (like C unions), with no
// tag saying which.  Reading a field is unsafe because it reinterprets the
// bytes.  Used mainly for C interop; prefer enums in Rust code.
#[repr(C)]
union FloatBits {
    f: f32,
    bits: u32,
}

fn union_demo() -> u32 {
    let u = FloatBits { f: 1.0 };
    // SAFETY: every bit pattern is a valid u32.
    let bits = unsafe { u.bits };
    println!("1.0f32 as bits via union: {bits:#010x} (safe way: {:#010x})", 1.0f32.to_bits());
    bits
}

// ---------------------------------------------------------------------------
// transmute: the most dangerous function
// ---------------------------------------------------------------------------
//
// `std::mem::transmute::<A, B>(x)` reinterprets the bytes of an A as a B.
// Both must have the same size, and that is ALL it checks.  Transmuting to a
// bool, char, enum or reference from arbitrary bytes is instant UB if the
// bytes are not a valid value.  There is almost always a safe alternative:
//     f32::to_bits / from_bits         u32::from_ne_bytes / to_le_bytes
//     ptr.cast::<T>()                  `as` for numbers and pointers
//     char::from_u32 (checked)         TryFrom for enums
// The compiler even warns about transmutes that have such a replacement.

fn main() {
    println!("== Raw pointers ==");
    raw_pointers();

    println!("\n== unsafe fn and safe abstractions ==");
    let v = [10, 20, 30];
    // SAFETY: 2 < v.len().
    let x = unsafe { get_unchecked_demo(&v, 2) };
    println!("get_unchecked_demo(&v, 2) = {x}");
    let mut data = [1, 2, 3, 4, 5];
    let (left, right) = my_split_at_mut(&mut data, 2);
    left[0] = 100;
    right[0] = 300; // two mutable halves at once
    println!("after my_split_at_mut edits: {data:?}");

    println!("\n== Calling C ==");
    println!("abs(-42) from the C runtime = {} (declared safe: no unsafe block)", abs(-42));
    let mut nums = [5, -3, 9, 0, 2];
    c_sort(&mut nums);
    println!("sorted by C's qsort with a Rust callback: {nums:?}");

    println!("\n== Exposing Rust with #[unsafe(no_mangle)] ==");
    println!("tour_add(2, 40) = {}", tour_add(2, 40));

    println!("\n== CString and CStr ==");
    c_strings();

    println!("\n== static mut ==");
    bump_counter();
    println!("counter after two bumps: {}", bump_counter());

    println!("\n== Unions ==");
    union_demo();
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: swap the two values the raw pointers point to.
    // Hint: read both with `*a` / `*b` inside an unsafe block (or use
    // std::ptr::swap), and write each into the other.
    ///
    /// # Safety
    ///
    /// `a` and `b` must be valid, aligned pointers to live i32 values.
    pub unsafe fn swap_raw(a: *mut i32, b: *mut i32) {
        todo!("swap through the pointers")
    }

    // TODO 2: return the length of `s` as C's strlen sees it, by converting
    // to a CString and calling `super::strlen`.  Return None if `s` contains
    // a '\0' (CString::new fails).
    // Hint: `let c = CString::new(s).ok()?;` then an unsafe call with
    // `c.as_ptr()` and a SAFETY comment.
    pub fn c_len(s: &str) -> Option<usize> {
        todo!("CString::new and strlen")
    }

    // TODO 3: reverse a slice in place using raw pointers: one pointer from
    // the front, one from the back, swap with `std::ptr::swap` and move them
    // towards each other until they meet.
    // Hint: `let p = v.as_mut_ptr();` then for i in 0..len/2 swap
    // `p.add(i)` and `p.add(len - 1 - i)`.  (In real code: `v.reverse()`.)
    pub fn reverse_raw(v: &mut [i32]) {
        todo!("swap pairs through raw pointers")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn raw_pointer_reads_and_writes() {
        assert_eq!(raw_pointers(), (15, 4));
    }

    #[test]
    fn split_at_mut_halves() {
        let mut a = [1, 2, 3];
        let (l, r) = my_split_at_mut(&mut a, 1);
        assert_eq!((l.len(), r.len()), (1, 2));
        r[1] = 9;
        assert_eq!(a, [1, 2, 9]);
    }

    #[test]
    #[should_panic(expected = "mid out of range")]
    fn split_at_mut_checks_bounds() {
        my_split_at_mut(&mut [1, 2], 3);
    }

    #[test]
    fn ffi_calls() {
        assert_eq!(abs(-7), 7);
        let mut v = [3, 1, 2];
        c_sort(&mut v);
        assert_eq!(v, [1, 2, 3]);
        assert_eq!(c_strings(), (8, "hello, C".to_string(), true));
        assert_eq!(tour_add(i32::MAX, 1), i32::MIN);
    }

    #[test]
    fn union_bits() {
        assert_eq!(union_demo(), 0x3f80_0000);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_swap_raw() {
        let (mut a, mut b) = (1, 2);
        // SAFETY: both point to live locals.
        unsafe { swap_raw(&raw mut a, &raw mut b) };
        assert_eq!((a, b), (2, 1));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_c_len() {
        assert_eq!(c_len("hello"), Some(5));
        assert_eq!(c_len(""), Some(0));
        assert_eq!(c_len("a\0b"), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_reverse_raw() {
        let mut v = [1, 2, 3, 4, 5];
        reverse_raw(&mut v);
        assert_eq!(v, [5, 4, 3, 2, 1]);
        let mut e: [i32; 0] = [];
        reverse_raw(&mut e);
        let mut two = [1, 2];
        reverse_raw(&mut two);
        assert_eq!(two, [2, 1]);
    }
}
