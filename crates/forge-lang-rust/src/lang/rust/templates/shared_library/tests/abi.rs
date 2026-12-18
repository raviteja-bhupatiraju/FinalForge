//! The exported functions, called as a C program would call them (through the rlib; `build.sh` also checks
//! the symbols of the built library with `nm`).

use std::ffi::{CStr, CString};
use std::ptr::{null, null_mut};

use $ID::*;

#[test]
fn small_functions() {
    assert_eq!($ID_version(), 1);
    assert_eq!($ID_add(2, 3), 5);
    assert_eq!($ID_add(i64::MAX, 1), i64::MIN, "wraps");
    assert_eq!($ID_fib(10), 55);
    assert_eq!($ID_fib(93), 12200160415121876738);
}

#[test]
fn checksum_is_adler32() {
    unsafe {
        assert_eq!($ID_checksum(b"abc".as_ptr(), 3), 0x024d_0127);
        assert_eq!($ID_checksum(null(), 0), 1);
        let big = vec![0xffu8; 100_000];
        assert_eq!($ID_checksum(big.as_ptr(), big.len()), reference(&big));
    }
}

/// Adler-32 the slow way, a modulo per byte.
fn reference(data: &[u8]) -> u32 {
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &x| {
        let a = (a + u32::from(x)) % 65521;
        (a, (b + a) % 65521)
    });
    (b << 16) | a
}

#[test]
fn words() {
    unsafe {
        let count = |s: &str| $ID_word_count(s.as_ptr().cast(), s.len());
        assert_eq!(count("a b  c"), 3);
        assert_eq!(count("  \t\n"), 0);
        assert_eq!(count("naïve café"), 2);
        assert_eq!($ID_word_count(null(), 0), 0);
    }
}

#[test]
fn stats_and_its_errors() {
    unsafe {
        let mut out = Stats::default();
        assert_eq!($ID_stats([1.0, 2.0, 3.0].as_ptr(), 3, &mut out), 0);
        assert_eq!(out, Stats { min: 1.0, max: 3.0, mean: 2.0 });
        assert_eq!($ID_stats([1.0].as_ptr(), 0, &mut out), 1);
        assert_eq!($ID_stats(null(), 3, &mut out), 2);
        assert_eq!($ID_stats([1.0].as_ptr(), 1, null_mut()), 2);
    }
}

#[test]
fn counter_counts_from_start() {
    unsafe {
        let c = $ID_counter_new(5);
        assert_eq!([$ID_counter_next(c), $ID_counter_next(c), $ID_counter_next(c)], [5, 6, 7]);
        $ID_counter_free(c);
        $ID_counter_free(null_mut());
        assert_eq!($ID_counter_next(null_mut()), 0);
    }
}

#[test]
fn greeting_is_owned_by_the_caller() {
    unsafe {
        let name = CString::new("Ada").unwrap();
        let s = $ID_greet(name.as_ptr());
        assert_eq!(CStr::from_ptr(s).to_str().unwrap(), "Hello, Ada!");
        $ID_string_free(s);
        let s = $ID_greet(null());
        assert_eq!(CStr::from_ptr(s).to_str().unwrap(), "Hello, world!");
        $ID_string_free(s);
        $ID_string_free(null_mut());
    }
}
