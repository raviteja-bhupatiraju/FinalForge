//! CamelHump word stops (IntelliJ's "Use CamelHumps words", Eclipse's
//! sub-word navigation): Ctrl+Left/Right and Ctrl+Backspace/Delete stop
//! inside `camelCase`, `PascalCase`, `snake_case` and `HTTPServer2Go`
//! names.  The functions work on one line's characters; columns are
//! character indexes.  Punctuation runs and blanks behave as in the plain
//! word motion.

use super::buffer::{is_blank, is_word};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Lower,
    Upper,
    Digit,
}

fn class(c: char) -> Class {
    if c.is_uppercase() {
        Class::Upper
    } else if c.is_numeric() {
        Class::Digit
    } else {
        Class::Lower
    }
}

fn run_end(chars: &[char], mut c: usize, k: Class) -> usize {
    while c < chars.len() && chars[c] != '_' && is_word(chars[c]) && class(chars[c]) == k {
        c += 1;
    }
    c
}

fn run_start(chars: &[char], mut c: usize, k: Class) -> usize {
    while c > 0 && chars[c - 1] != '_' && is_word(chars[c - 1]) && class(chars[c - 1]) == k {
        c -= 1;
    }
    c
}

/// The end of the hump (or punctuation run) after `col`, blanks skipped.
pub(super) fn hump_right(chars: &[char], col: usize) -> usize {
    let n = chars.len();
    let mut c = col.min(n);
    while c < n && is_blank(chars[c]) {
        c += 1;
    }
    if c < n && !is_word(chars[c]) {
        while c < n && !is_word(chars[c]) && !is_blank(chars[c]) {
            c += 1;
        }
        return c;
    }
    while c < n && chars[c] == '_' {
        c += 1;
    }
    if c >= n {
        return c;
    }
    match class(chars[c]) {
        Class::Upper => {
            let end = run_end(chars, c, Class::Upper);
            if end - c > 1 {
                // `XMLHttp`: the last capital starts the next hump.
                if end < n
                    && class(chars[end]) == Class::Lower
                    && chars[end] != '_'
                    && is_word(chars[end])
                {
                    end - 1
                } else {
                    end
                }
            } else {
                run_end(chars, end, Class::Lower)
            }
        }
        k => run_end(chars, c, k),
    }
}

/// The start of the hump (or punctuation run) before `col`, blanks skipped.
pub(super) fn hump_left(chars: &[char], col: usize) -> usize {
    let mut c = col.min(chars.len());
    while c > 0 && is_blank(chars[c - 1]) {
        c -= 1;
    }
    if c == 0 {
        return 0;
    }
    if !is_word(chars[c - 1]) {
        while c > 0 && !is_word(chars[c - 1]) && !is_blank(chars[c - 1]) {
            c -= 1;
        }
        return c;
    }
    while c > 0 && chars[c - 1] == '_' {
        c -= 1;
    }
    if c == 0 {
        return 0;
    }
    match class(chars[c - 1]) {
        Class::Lower => {
            let s = run_start(chars, c, Class::Lower);
            if s > 0 && chars[s - 1] != '_' && class(chars[s - 1]) == Class::Upper {
                s - 1
            } else {
                s
            }
        }
        k => run_start(chars, c, k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops_right(s: &str) -> Vec<usize> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut c = 0;
        while c < chars.len() {
            c = hump_right(&chars, c);
            out.push(c);
        }
        out
    }

    fn stops_left(s: &str) -> Vec<usize> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut c = chars.len();
        while c > 0 {
            c = hump_left(&chars, c);
            out.push(c);
        }
        out
    }

    #[test]
    fn camel_pascal_and_snake_stop_at_each_hump() {
        assert_eq!(stops_right("fooBarBaz"), [3, 6, 9]);
        assert_eq!(stops_right("FooBar"), [3, 6]);
        assert_eq!(stops_right("foo_bar_baz"), [3, 7, 11]);
        assert_eq!(stops_left("fooBarBaz"), [6, 3, 0]);
        assert_eq!(stops_left("foo_bar"), [4, 0]);
    }

    #[test]
    fn acronyms_and_digits_are_their_own_humps() {
        assert_eq!(stops_right("XMLHttp"), [3, 7]);
        assert_eq!(stops_left("XMLHttp"), [3, 0]);
        assert_eq!(stops_right("utf8Value"), [3, 4, 9]);
        assert_eq!(stops_left("utf8Value"), [4, 3, 0]);
    }

    #[test]
    fn punctuation_and_blanks_move_as_plain_words() {
        let chars: Vec<char> = "a.fooBar  ->  b".chars().collect();
        let right: Vec<usize> = [0, 1, 2, 5, 8, 12].map(|c| hump_right(&chars, c)).to_vec();
        assert_eq!(right, [1, 2, 5, 8, 12, 15]);
        let left: Vec<usize> = [15, 14, 10, 5].map(|c| hump_left(&chars, c)).to_vec();
        assert_eq!(left, [14, 10, 5, 2]);
    }
}
