//! The Zig and Nim libraries, seen from Rust: their C functions declared
//! (`extern "C"`), and a safe Rust API over them, which the form uses.
//!
//! Each function has a Rust fallback, used when the library was not built
//! (its compiler was missing, or the feature is off: see build.rs), so
//! the program works with Rust alone.  The tests check that the Zig and
//! Nim answers are the Rust ones.
//!
//! What crosses the boundary, and who owns it:
//!
//! | what | how | owner |
//! |---|---|---|
//! | pixels | `*mut u32` + length, changed in place | Rust (lent for the call) |
//! | text in | `*const u8` + length (`&str` has no NUL) | Rust (lent for the call) |
//! | HTML out | NUL-terminated, from `ts_render_html` | Nim: given back to `ts_free` |
//! | words to a callback | pointer + length | Nim (valid during the call) |
//! | statistics | `#[repr(C)]` struct filled in place | Rust |
//! | errors | Zig: a status code; Nim: -1 or null, then `ts_last_error` | - |
//! | callbacks | `extern "C" fn` + `*mut c_void` for the closure | Rust |

// CStr and c_char serve the libraries' declarations (not the fallbacks).
#[allow(unused_imports)]
use std::ffi::{CStr, c_char, c_int, c_void};

/// The text statistics (`TextStats` of nim/textstats.nim, field for field).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextStats {
    pub chars: i64,
    pub words: i64,
    pub lines: i64,
    pub sentences: i64,
    pub unique_words: i64,
    pub avg_word_len: f64,
}

/// A pixel filter's error (`Status` of zig/filters.zig).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterError {
    BadSize,
    BadRadius,
    Cancelled,
    NoMemory,
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FilterError::BadSize => "the pixels are not width x height",
            FilterError::BadRadius => "the blur radius must be 1 to 64",
            FilterError::Cancelled => "cancelled",
            FilterError::NoMemory => "out of memory",
        })
    }
}

impl std::error::Error for FilterError {}

/// A status code from Zig as a `Result`.
fn status(code: c_int) -> Result<(), FilterError> {
    match code {
        0 => Ok(()),
        1 => Err(FilterError::BadSize),
        2 => Err(FilterError::BadRadius),
        3 => Err(FilterError::Cancelled),
        _ => Err(FilterError::NoMemory),
    }
}

/// The progress callback's C type (`Progress` of filters.zig).
type ProgressFn = extern "C" fn(user: *mut c_void, done: u32, total: u32) -> bool;
/// The word callback's C type (`WordCallback` of textstats.nim).
type WordFn = extern "C" fn(user: *mut c_void, word: *const u8, len: usize, count: i64);

#[cfg(has_zig)]
unsafe extern "C" {
    fn pf_version() -> *const c_char;
    fn pf_crc32(data: *const u8, len: usize) -> u32;
    fn pf_grayscale(pixels: *mut u32, len: usize, width: u32, height: u32) -> c_int;
    fn pf_invert(pixels: *mut u32, len: usize, width: u32, height: u32) -> c_int;
    fn pf_box_blur(
        pixels: *mut u32,
        len: usize,
        width: u32,
        height: u32,
        radius: u32,
        progress: Option<ProgressFn>,
        user: *mut c_void,
    ) -> c_int;
}

#[cfg(has_nim)]
unsafe extern "C" {
    fn textstatsNimMain();
    fn ts_analyze(text: *const u8, len: usize, stats: *mut TextStats) -> c_int;
    fn ts_top_words(
        text: *const u8,
        len: usize,
        n: c_int,
        callback: WordFn,
        user: *mut c_void,
    ) -> c_int;
    fn ts_render_html(text: *const u8, len: usize) -> *mut c_char;
    fn ts_free(p: *mut c_char);
    fn ts_last_error() -> *const c_char;
}

/// Who does the pixels: "Zig 0.17.0", or the fallback.
pub fn zig_part() -> String {
    #[cfg(has_zig)]
    {
        // A static string of the library's: borrowed, never freed.
        let v = unsafe { CStr::from_ptr(pf_version()) };
        format!("{} ({})", env!("POLYGLOT_ZIG"), v.to_string_lossy())
    }
    #[cfg(not(has_zig))]
    {
        "Rust fallback (the Zig library was not built in)".to_string()
    }
}

/// Who does the text: "Nim 2.2.12", or the fallback.
pub fn nim_part() -> String {
    #[cfg(has_nim)]
    {
        env!("POLYGLOT_NIM").to_string()
    }
    #[cfg(not(has_nim))]
    {
        "Rust fallback (the Nim library was not built in)".to_string()
    }
}

// ---- Zig: pixels ----------------------------------------------------------------

/// The CRC-32 of the pixels' bytes.
pub fn crc32(pixels: &[u32]) -> u32 {
    // The same memory seen as bytes (no copy).
    let bytes = unsafe {
        std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), std::mem::size_of_val(pixels))
    };
    #[cfg(has_zig)]
    return unsafe { pf_crc32(bytes.as_ptr(), bytes.len()) };
    #[cfg(not(has_zig))]
    return fallback::crc32(bytes);
}

/// Grays the pixels (`width` x `height`) in place.
pub fn grayscale(pixels: &mut [u32], width: u32, height: u32) -> Result<(), FilterError> {
    #[cfg(has_zig)]
    return status(unsafe { pf_grayscale(pixels.as_mut_ptr(), pixels.len(), width, height) });
    #[cfg(not(has_zig))]
    return status(fallback::grayscale(pixels, width, height));
}

/// Inverts the pixels' colors in place.
pub fn invert(pixels: &mut [u32], width: u32, height: u32) -> Result<(), FilterError> {
    #[cfg(has_zig)]
    return status(unsafe { pf_invert(pixels.as_mut_ptr(), pixels.len(), width, height) });
    #[cfg(not(has_zig))]
    return status(fallback::invert(pixels, width, height));
}

/// Blurs the pixels in place; `progress(done, total)` hears as it goes and
/// returns false to cancel.
pub fn box_blur(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    radius: u32,
    progress: &mut dyn FnMut(u32, u32) -> bool,
) -> Result<(), FilterError> {
    // A closure is not a C function: Zig gets this function, and a pointer
    // to the closure as its `user` pointer, which it passes back.
    extern "C" fn trampoline(user: *mut c_void, done: u32, total: u32) -> bool {
        // A panic here would abort (it cannot unwind through Zig).
        let progress = unsafe { &mut *(user as *mut &mut dyn FnMut(u32, u32) -> bool) };
        progress(done, total)
    }
    let mut progress = progress;
    let user = &mut progress as *mut &mut dyn FnMut(u32, u32) -> bool as *mut c_void;
    #[cfg(has_zig)]
    return status(unsafe {
        pf_box_blur(
            pixels.as_mut_ptr(),
            pixels.len(),
            width,
            height,
            radius,
            Some(trampoline),
            user,
        )
    });
    #[cfg(not(has_zig))]
    return status(fallback::box_blur(
        pixels, width, height, radius, trampoline, user,
    ));
}

// ---- Nim: text ------------------------------------------------------------------

/// Starts Nim's runtime, once.
#[cfg(has_nim)]
fn nim() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| unsafe { textstatsNimMain() });
}

/// Nim's last error message.
#[cfg(has_nim)]
fn nim_error() -> String {
    unsafe { CStr::from_ptr(ts_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// The statistics of `text`.
pub fn analyze(text: &str) -> Result<TextStats, String> {
    #[cfg(has_nim)]
    {
        nim();
        let mut stats = TextStats::default();
        if unsafe { ts_analyze(text.as_ptr(), text.len(), &mut stats) } != 0 {
            return Err(nim_error());
        }
        Ok(stats)
    }
    #[cfg(not(has_nim))]
    return Ok(fallback::analyze(text));
}

/// The `n` most frequent words of `text` with their counts, most frequent
/// first.  The library calls back once per word.
pub fn top_words(text: &str, n: usize) -> Result<Vec<(String, i64)>, String> {
    // The callback copies each word: the library's memory is only lent.
    extern "C" fn collect(user: *mut c_void, word: *const u8, len: usize, count: i64) {
        let out = unsafe { &mut *(user as *mut Vec<(String, i64)>) };
        let word = unsafe { std::slice::from_raw_parts(word, len) };
        out.push((String::from_utf8_lossy(word).into_owned(), count));
    }
    let mut out: Vec<(String, i64)> = Vec::new();
    let user = &mut out as *mut Vec<(String, i64)> as *mut c_void;
    #[cfg(has_nim)]
    {
        nim();
        if unsafe { ts_top_words(text.as_ptr(), text.len(), n as c_int, collect, user) } < 0 {
            return Err(nim_error());
        }
    }
    #[cfg(not(has_nim))]
    fallback::top_words(text, n, collect, user);
    Ok(out)
}

/// `text` (Markdown-ish) as HTML; an error for an unclosed code block.
pub fn render_html(text: &str) -> Result<String, String> {
    #[cfg(has_nim)]
    {
        nim();
        let p = unsafe { ts_render_html(text.as_ptr(), text.len()) };
        if p.is_null() {
            return Err(nim_error());
        }
        // Copied into a Rust String, then given back to Nim, whose
        // allocator made it.
        let html = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { ts_free(p) };
        Ok(html)
    }
    #[cfg(not(has_nim))]
    return fallback::render_html(text);
}

/// The same work in Rust: what the program uses when Zig or Nim were not
/// there, and what the tests compare them with.
#[allow(dead_code)]
pub mod fallback {
    use std::collections::HashMap;
    use std::ffi::c_void;

    use super::TextStats;

    pub fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for b in bytes {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn size_ok(pixels: &[u32], width: u32, height: u32) -> bool {
        pixels.len() == width as usize * height as usize
    }

    fn unpack(p: u32) -> [u32; 4] {
        [p >> 24, (p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF]
    }

    fn pack(c: [u32; 4]) -> u32 {
        c[0] << 24 | c[1] << 16 | c[2] << 8 | c[3]
    }

    pub fn grayscale(pixels: &mut [u32], width: u32, height: u32) -> i32 {
        if !size_ok(pixels, width, height) {
            return 1;
        }
        for p in pixels {
            let [a, r, g, b] = unpack(*p);
            let y = (299 * r + 587 * g + 114 * b + 500) / 1000;
            *p = pack([a, y, y, y]);
        }
        0
    }

    pub fn invert(pixels: &mut [u32], width: u32, height: u32) -> i32 {
        if !size_ok(pixels, width, height) {
            return 1;
        }
        pixels.iter_mut().for_each(|p| *p ^= 0x00FF_FFFF);
        0
    }

    fn blur_line(src: &[u32], radius: usize) -> Vec<u32> {
        let last = src.len() as isize - 1;
        let at = |i: isize| unpack(src[i.clamp(0, last) as usize]);
        let count = 2 * radius as u32 + 1;
        let mut sum = [0u32; 4];
        for i in -(radius as isize)..=radius as isize {
            at(i).iter().zip(sum.iter_mut()).for_each(|(v, s)| *s += v);
        }
        let mut out = Vec::with_capacity(src.len());
        for k in 0..src.len() as isize {
            out.push(pack(sum.map(|s| s / count)));
            at(k - radius as isize)
                .iter()
                .zip(sum.iter_mut())
                .for_each(|(v, s)| *s -= v);
            at(k + radius as isize + 1)
                .iter()
                .zip(sum.iter_mut())
                .for_each(|(v, s)| *s += v);
        }
        out
    }

    pub fn box_blur(
        pixels: &mut [u32],
        width: u32,
        height: u32,
        radius: u32,
        progress: super::ProgressFn,
        user: *mut c_void,
    ) -> i32 {
        if !size_ok(pixels, width, height) {
            return 1;
        }
        if radius == 0 || radius > 64 {
            return 2;
        }
        let (w, h, r) = (width as usize, height as usize, radius as usize);
        let total = width + height;
        for y in 0..h {
            let row = blur_line(&pixels[y * w..(y + 1) * w], r);
            pixels[y * w..(y + 1) * w].copy_from_slice(&row);
            if !progress(user, y as u32 + 1, total) {
                return 3;
            }
        }
        for x in 0..w {
            let col: Vec<u32> = (0..h).map(|y| pixels[y * w + x]).collect();
            for (y, p) in blur_line(&col, r).into_iter().enumerate() {
                pixels[y * w + x] = p;
            }
            if !progress(user, height + x as u32 + 1, total) {
                return 3;
            }
        }
        0
    }

    /// The words, lower case: runs of letters, digits and apostrophes.
    fn words(text: &str) -> Vec<String> {
        text.split(|c: char| !(c.is_alphabetic() || c.is_ascii_digit() || c == '\''))
            .map(|w| w.trim_matches('\'').to_lowercase())
            .filter(|w| !w.is_empty())
            .collect()
    }

    pub fn analyze(text: &str) -> TextStats {
        let words = words(text);
        let mut unique: Vec<&String> = words.iter().collect();
        unique.sort();
        unique.dedup();
        let letters: usize = words.iter().map(|w| w.chars().count()).sum();
        let b = text.as_bytes();
        let sentences = b
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                matches!(c, b'.' | b'!' | b'?')
                    && b.get(i + 1).is_none_or(|n| n.is_ascii_whitespace())
            })
            .count();
        TextStats {
            chars: text.chars().count() as i64,
            words: words.len() as i64,
            lines: if text.is_empty() {
                0
            } else {
                text.lines().count() as i64 + text.ends_with('\n') as i64
            },
            sentences: sentences as i64,
            unique_words: unique.len() as i64,
            avg_word_len: if words.is_empty() {
                0.0
            } else {
                letters as f64 / words.len() as f64
            },
        }
    }

    pub fn top_words(text: &str, n: usize, callback: super::WordFn, user: *mut c_void) {
        let mut counts: HashMap<String, i64> = HashMap::new();
        for w in words(text) {
            *counts.entry(w).or_default() += 1;
        }
        let mut top: Vec<(String, i64)> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (w, c) in top.into_iter().take(n) {
            callback(user, w.as_ptr(), w.len(), c);
        }
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn inline(s: &str) -> String {
        let mut out = String::new();
        let (mut bold, mut italic) = (false, false);
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if c == '`'
                && let Some(close) = rest[1..].find('`')
            {
                out.push_str(&format!("<code>{}</code>", escape(&rest[1..1 + close])));
                rest = &rest[close + 2..];
                continue;
            }
            if rest.starts_with("**") {
                out.push_str(if bold { "</strong>" } else { "<strong>" });
                bold = !bold;
                rest = &rest[2..];
                continue;
            }
            if c == '*' {
                out.push_str(if italic { "</em>" } else { "<em>" });
                italic = !italic;
            } else {
                out.push_str(&escape(&c.to_string()));
            }
            rest = &rest[c.len_utf8()..];
        }
        if italic {
            out.push_str("</em>");
        }
        if bold {
            out.push_str("</strong>");
        }
        out
    }

    pub fn render_html(text: &str) -> Result<String, String> {
        let mut html = String::new();
        let mut para: Vec<&str> = Vec::new();
        let (mut in_list, mut fence) = (false, None);
        let flush = |para: &mut Vec<&str>, html: &mut String| {
            if !para.is_empty() {
                html.push_str(&format!("<p>{}</p>\n", inline(&para.join(" "))));
                para.clear();
            }
        };
        for (n, line) in text.lines().enumerate() {
            if fence.is_some() {
                if line.trim() == "```" {
                    html.push_str("</code></pre>\n");
                    fence = None;
                } else {
                    html.push_str(&escape(line));
                    html.push('\n');
                }
                continue;
            }
            let t = line.trim();
            if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                flush(&mut para, &mut html);
                if !in_list {
                    html.push_str("<ul>\n");
                    in_list = true;
                }
                html.push_str(&format!("  <li>{}</li>\n", inline(item)));
                continue;
            }
            if in_list {
                html.push_str("</ul>\n");
                in_list = false;
            }
            if t.starts_with("```") {
                flush(&mut para, &mut html);
                html.push_str("<pre><code>");
                fence = Some(n + 1);
            } else if t.starts_with('#') {
                flush(&mut para, &mut html);
                let level = (t.len() - t.trim_start_matches('#').len()).min(6);
                html.push_str(&format!(
                    "<h{level}>{}</h{level}>\n",
                    inline(t[level..].trim())
                ));
            } else if t.is_empty() {
                flush(&mut para, &mut html);
            } else {
                para.push(t);
            }
        }
        if let Some(line) = fence {
            return Err(format!(
                "the code block opened at line {line} is not closed (```)"
            ));
        }
        if in_list {
            html.push_str("</ul>\n");
        }
        flush(&mut para, &mut html);
        Ok(html)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Polyglot\n\nRust calls *Zig* and **Nim**; Nim calls Rust back.\nThe cat sat. The cat ran!\n\n- one\n- two `x<y`\n";

    fn image() -> Vec<u32> {
        (0..40 * 30u32)
            .map(|i| 0xFF00_0000 | (i.wrapping_mul(2_654_435_761) >> 8) & 0xFF_FFFF)
            .collect()
    }

    #[test]
    fn says_who_does_the_work() {
        eprintln!("pixels: {}\ntext: {}", zig_part(), nim_part());
        assert!(!zig_part().is_empty() && !nim_part().is_empty());
    }

    #[test]
    fn crc32_is_the_standard_one() {
        assert_eq!(fallback::crc32(b"123456789"), 0xCBF4_3926);
        let px = image();
        let bytes: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        assert_eq!(crc32(&px), fallback::crc32(&bytes));
    }

    #[test]
    fn filters_agree_with_rust() {
        let (w, h) = (40, 30);
        let mut a = image();
        let mut b = image();
        grayscale(&mut a, w, h).unwrap();
        assert_eq!(fallback::grayscale(&mut b, w, h), 0);
        assert_eq!(a, b);
        invert(&mut a, w, h).unwrap();
        fallback::invert(&mut b, w, h);
        assert_eq!(a, b);
        let mut calls = 0;
        box_blur(&mut a, w, h, 3, &mut |done, total| {
            calls += 1;
            assert!(done <= total);
            true
        })
        .unwrap();
        extern "C" fn yes(_: *mut c_void, _: u32, _: u32) -> bool {
            true
        }
        fallback::box_blur(&mut b, w, h, 3, yes, std::ptr::null_mut());
        assert_eq!(a, b);
        assert_eq!(calls, w + h);
    }

    #[test]
    fn filter_errors_become_results() {
        let mut px = image();
        assert_eq!(invert(&mut px, 41, 30), Err(FilterError::BadSize));
        assert_eq!(
            box_blur(&mut px, 40, 30, 0, &mut |_, _| true),
            Err(FilterError::BadRadius)
        );
        // The callback cancels after 5 rows.
        assert_eq!(
            box_blur(&mut px, 40, 30, 2, &mut |done, _| done < 5),
            Err(FilterError::Cancelled)
        );
    }

    #[test]
    fn text_agrees_with_rust() {
        let s = analyze(TEXT).unwrap();
        assert_eq!(s, fallback::analyze(TEXT));
        assert_eq!((s.words, s.unique_words, s.sentences), (20, 15, 3), "{s:?}");
        let top = top_words(TEXT, 3).unwrap();
        assert_eq!(
            top,
            vec![
                ("calls".to_string(), 2),
                ("cat".to_string(), 2),
                ("nim".to_string(), 2)
            ]
        );
        let html = render_html(TEXT).unwrap();
        assert_eq!(html, fallback::render_html(TEXT).unwrap());
        assert!(
            html.starts_with(
                "<h1>Polyglot</h1>\n<p>Rust calls <em>Zig</em> and <strong>Nim</strong>;"
            ),
            "{html}"
        );
        assert!(html.contains("<li>two <code>x&lt;y</code></li>"), "{html}");
    }

    #[test]
    fn text_errors_become_results() {
        let e = render_html("Intro\n\n```\nfn main() {}\n").unwrap_err();
        assert_eq!(e, "the code block opened at line 3 is not closed (```)");
        // And the library still works after an error.
        assert!(render_html("fine").is_ok());
    }

    #[test]
    fn non_ascii_text() {
        let t = "Été, café: naïve café!";
        assert_eq!(analyze(t).unwrap(), fallback::analyze(t));
        assert_eq!(top_words(t, 1).unwrap(), vec![("café".to_string(), 2)]);
    }
}
