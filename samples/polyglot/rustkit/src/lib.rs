//! rustkit: Rust's crates for programs in other languages.  Markdown
//! (pulldown-cmark), regular expressions (regex) and a word index, behind
//! a C interface: `include/rustkit.h`, which cbindgen writes from this file
//! at every build (build.rs), so the header and the code never disagree.
//! The Nim and Zig applications beside it (../nim-app, ../zig-app) use it.
//!
//! The rules of the interface, which every function keeps:
//!
//! * Strings in are NUL-terminated UTF-8, borrowed for the call.
//! * A string out (`rk_markdown_to_html`) belongs to the caller, who gives
//!   it back to `rk_string_free`: Rust's allocator made it, Rust's frees it.
//! * An object (`RkIndex`) is an opaque pointer: made by `rk_index_new`,
//!   used through functions, freed by `rk_index_free`.
//! * Callbacks get the caller's `user` pointer back, and strings that are
//!   only valid during the call.
//! * Errors are a return value (NULL, or a negative number) and a message
//!   from `rk_last_error`.  A panic never unwinds into the caller: it is
//!   caught at the boundary and becomes an error too.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Called for each match: its byte offsets in the text (start, end).
pub type RkMatchFn = Option<extern "C" fn(user: *mut c_void, start: usize, end: usize)>;

/// Called for each word: the word (NUL-terminated, valid during the call)
/// and how often it occurs.
pub type RkWordFn = Option<extern "C" fn(user: *mut c_void, word: *const c_char, count: usize)>;

/// A word index: words and how often they occur, across the texts added.
/// Opaque to C (only a pointer).
pub struct RkIndex {
    counts: HashMap<String, usize>,
}

thread_local! {
    /// The message of the last error on this thread.
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(message: impl Into<String>) {
    let message = CString::new(message.into().replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
}

/// Runs `f`, turning an `Err` or a panic into `failed` and a message.
fn boundary<T>(failed: T, f: impl FnOnce() -> Result<T, String>) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            set_error(e);
            failed
        }
        Err(panic) => {
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            set_error(format!("rustkit panicked: {what}"));
            failed
        }
    }
}

/// A borrowed C string as `&str`.
fn text<'a>(p: *const c_char, what: &str) -> Result<&'a str, String> {
    if p.is_null() {
        return Err(format!("{what} is NULL"));
    }
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map_err(|e| format!("{what} is not UTF-8: {e}"))
}

/// The library's name and version (a static string: do not free it).
#[unsafe(no_mangle)]
pub extern "C" fn rk_version() -> *const c_char {
    concat!("rustkit ", env!("CARGO_PKG_VERSION"), "\0")
        .as_ptr()
        .cast()
}

/// The message of the last error on this thread (valid until the next
/// call on it; do not free it).
#[unsafe(no_mangle)]
pub extern "C" fn rk_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// `markdown` (CommonMark, with tables and strikethrough) as HTML: a new
/// string for `rk_string_free`, or NULL and `rk_last_error`.
#[unsafe(no_mangle)]
pub extern "C" fn rk_markdown_to_html(markdown: *const c_char) -> *mut c_char {
    boundary(std::ptr::null_mut(), || {
        let md = text(markdown, "markdown")?;
        let options =
            pulldown_cmark::Options::ENABLE_TABLES | pulldown_cmark::Options::ENABLE_STRIKETHROUGH;
        let mut html = String::new();
        pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new_ext(md, options));
        // Ownership goes to the caller, until rk_string_free.
        Ok(CString::new(html).map_err(|e| e.to_string())?.into_raw())
    })
}

/// Frees a string this library returned (NULL is allowed).
#[unsafe(no_mangle)]
pub extern "C" fn rk_string_free(s: *mut c_char) {
    if !s.is_null() {
        // Back into the CString it came from, which drops it.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Finds every match of the regular expression `pattern` (Rust's regex
/// syntax) in `text`, calling `on_match` for each: the number of matches,
/// or -1 and `rk_last_error` (a bad pattern says what is wrong with it).
#[unsafe(no_mangle)]
pub extern "C" fn rk_regex_find(
    pattern: *const c_char,
    text: *const c_char,
    on_match: RkMatchFn,
    user: *mut c_void,
) -> i32 {
    boundary(-1, || {
        let re = regex::Regex::new(self::text(pattern, "pattern")?).map_err(|e| e.to_string())?;
        let mut n = 0;
        for m in re.find_iter(self::text(text, "text")?) {
            if let Some(f) = on_match {
                f(user, m.start(), m.end());
            }
            n += 1;
        }
        Ok(n)
    })
}

/// A new, empty word index, for `rk_index_free`.
#[unsafe(no_mangle)]
pub extern "C" fn rk_index_new() -> *mut RkIndex {
    Box::into_raw(Box::new(RkIndex {
        counts: HashMap::new(),
    }))
}

/// Adds the words of `text` (letters and digits, lower-cased) to the
/// index: the number of words added, or -1 and `rk_last_error`.
#[unsafe(no_mangle)]
pub extern "C" fn rk_index_add(index: *mut RkIndex, text: *const c_char) -> i32 {
    boundary(-1, || {
        let index = unsafe { index.as_mut() }.ok_or("index is NULL")?;
        let mut n = 0;
        for w in self::text(text, "text")?
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            *index.counts.entry(w.to_lowercase()).or_default() += 1;
            n += 1;
        }
        Ok(n)
    })
}

/// How many different words the index has.
#[unsafe(no_mangle)]
pub extern "C" fn rk_index_len(index: *const RkIndex) -> usize {
    unsafe { index.as_ref() }.map_or(0, |i| i.counts.len())
}

/// Calls `on_word` for the `n` most frequent words, most frequent first
/// (ties in alphabetical order): how many, or -1 and `rk_last_error`.
#[unsafe(no_mangle)]
pub extern "C" fn rk_index_top(
    index: *const RkIndex,
    n: usize,
    on_word: RkWordFn,
    user: *mut c_void,
) -> i32 {
    boundary(-1, || {
        let index = unsafe { index.as_ref() }.ok_or("index is NULL")?;
        let on_word = on_word.ok_or("on_word is NULL")?;
        let mut words: Vec<(&String, &usize)> = index.counts.iter().collect();
        words.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        let top = &words[..n.min(words.len())];
        for (w, c) in top {
            // A NUL-terminated copy, dropped once the callback returns.
            let w = CString::new(w.as_str()).map_err(|e| e.to_string())?;
            on_word(user, w.as_ptr(), **c);
        }
        Ok(top.len() as i32)
    })
}

/// Frees an index (NULL is allowed).
#[unsafe(no_mangle)]
pub extern "C" fn rk_index_free(index: *mut RkIndex) {
    if !index.is_null() {
        drop(unsafe { Box::from_raw(index) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    fn last_error() -> String {
        unsafe { CStr::from_ptr(rk_last_error()) }
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn markdown_round_trip() {
        let html = rk_markdown_to_html(c("# Hi\n\n*a* | b\n--|--\n1 | ~~2~~\n").as_ptr());
        let s = unsafe { CStr::from_ptr(html) }
            .to_str()
            .unwrap()
            .to_string();
        rk_string_free(html);
        assert!(s.starts_with("<h1>Hi</h1>\n<table>"), "{s}");
        assert!(s.contains("<del>2</del>"), "{s}");
        assert!(rk_markdown_to_html(std::ptr::null()).is_null());
        assert_eq!(last_error(), "markdown is NULL");
    }

    #[test]
    fn regex_calls_back_per_match() {
        extern "C" fn push(user: *mut c_void, start: usize, end: usize) {
            unsafe { &mut *(user as *mut Vec<(usize, usize)>) }.push((start, end));
        }
        let mut found: Vec<(usize, usize)> = Vec::new();
        let n = rk_regex_find(
            c(r"\d+").as_ptr(),
            c("a1 b22 c333").as_ptr(),
            Some(push),
            &mut found as *mut _ as *mut c_void,
        );
        assert_eq!((n, found), (3, vec![(1, 2), (4, 6), (8, 11)]));
        assert_eq!(
            rk_regex_find(c("(").as_ptr(), c("x").as_ptr(), None, std::ptr::null_mut()),
            -1
        );
        assert!(last_error().contains("unclosed group"), "{}", last_error());
    }

    #[test]
    fn index_counts_words() {
        extern "C" fn push(user: *mut c_void, word: *const c_char, count: usize) {
            let w = unsafe { CStr::from_ptr(word) }
                .to_string_lossy()
                .into_owned();
            unsafe { &mut *(user as *mut Vec<(String, usize)>) }.push((w, count));
        }
        let index = rk_index_new();
        assert_eq!(
            rk_index_add(index, c("The cat, the hat. THE END").as_ptr()),
            6
        );
        assert_eq!(rk_index_len(index), 4);
        let mut top: Vec<(String, usize)> = Vec::new();
        assert_eq!(
            rk_index_top(index, 2, Some(push), &mut top as *mut _ as *mut c_void),
            2
        );
        assert_eq!(top, vec![("the".to_string(), 3), ("cat".to_string(), 1)]);
        assert_eq!(rk_index_top(index, 2, None, std::ptr::null_mut()), -1);
        rk_index_free(index);
        assert_eq!(rk_index_add(std::ptr::null_mut(), c("x").as_ptr()), -1);
        assert_eq!(last_error(), "index is NULL");
    }

    #[test]
    fn panics_stop_at_the_boundary() {
        let r = boundary(-1, || -> Result<i32, String> { panic!("boom") });
        assert_eq!(
            (r, last_error()),
            (-1, "rustkit panicked: boom".to_string())
        );
    }
}
