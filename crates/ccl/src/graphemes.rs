//! Caret steps and deletion by grapheme cluster (`e` + U+0301, an emoji with a skin tone, a ZWJ
//! family, a flag), for the line edit, the rich edit and the code editor. Columns are `char`
//! indices; nothing here changes what a column means.

use unicode_segmentation::GraphemeCursor;

/// The byte index of char column `col` of `text` (its length past the end).
fn byte_of(text: &str, col: usize) -> usize {
    text.char_indices().nth(col).map_or(text.len(), |(b, _)| b)
}

fn col_of(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// The column of the grapheme boundary after `col` (`col` itself at the end of `text`).
pub(crate) fn next_boundary(text: &str, col: usize) -> usize {
    if text.is_ascii() {
        return (col + 1).min(text.len());
    }
    let byte = byte_of(text, col);
    if byte >= text.len() {
        return col;
    }
    let mut gc = GraphemeCursor::new(byte, text.len(), true);
    match gc.next_boundary(text, 0) {
        Ok(Some(b)) => col_of(text, b),
        _ => text.chars().count(),
    }
}

/// The column of the grapheme boundary before `col` (0 at the start).
pub(crate) fn prev_boundary(text: &str, col: usize) -> usize {
    if col == 0 {
        return 0;
    }
    if text.is_ascii() {
        return col.min(text.len()) - 1;
    }
    let byte = byte_of(text, col);
    if byte == 0 {
        return 0;
    }
    let mut gc = GraphemeCursor::new(byte, text.len(), true);
    match gc.prev_boundary(text, 0) {
        Ok(Some(b)) => col_of(text, b),
        _ => 0,
    }
}

#[cfg_attr(not(feature = "code-editor-core"), allow(dead_code))]
/// `col` moved back to the start of the grapheme cluster it is inside (mouse hit-testing).
pub(crate) fn snap_boundary(text: &str, col: usize) -> usize {
    if text.is_ascii() {
        return col;
    }
    let byte = byte_of(text, col);
    if byte == 0 || byte >= text.len() {
        return col;
    }
    let mut gc = GraphemeCursor::new(byte, text.len(), true);
    match gc.is_boundary(text, 0) {
        Ok(false) => match gc.prev_boundary(text, 0) {
            Ok(Some(b)) => col_of(text, b),
            _ => col,
        },
        _ => col,
    }
}

/// [`next_boundary`] over `len` characters read through `at`: no string for the usual case of
/// two ASCII neighbors.
pub(crate) fn next_boundary_by(len: usize, at: impl Fn(usize) -> char, idx: usize) -> usize {
    if idx >= len {
        return len;
    }
    if at(idx).is_ascii() && (idx + 1 >= len || at(idx + 1).is_ascii()) {
        return idx + 1;
    }
    let text: String = (0..len).map(at).collect();
    next_boundary(&text, idx)
}

/// [`prev_boundary`] over `len` characters read through `at`.
pub(crate) fn prev_boundary_by(len: usize, at: impl Fn(usize) -> char, idx: usize) -> usize {
    let idx = idx.min(len);
    if idx == 0 {
        return 0;
    }
    if at(idx - 1).is_ascii() && (idx < 2 || at(idx - 2).is_ascii()) {
        return idx - 1;
    }
    let text: String = (0..len).map(at).collect();
    prev_boundary(&text, idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_are_one_step() {
        assert_eq!(next_boundary("e\u{301}x", 0), 2);
        assert_eq!(prev_boundary("e\u{301}x", 2), 0);
        let family = "👨\u{200D}👩\u{200D}👧 a";
        assert_eq!(next_boundary(family, 0), 5);
        assert_eq!(prev_boundary(family, 5), 0);
        assert_eq!(next_boundary("🇩🇪x", 0), 2);
        assert_eq!(snap_boundary("🇩🇪x", 1), 0);
        assert_eq!(next_boundary("abc", 1), 2);
        assert_eq!(prev_boundary("abc", 1), 0);
        assert_eq!(next_boundary("abc", 3), 3);
        let v: Vec<char> = "a🇩🇪".chars().collect();
        assert_eq!(next_boundary_by(v.len(), |i| v[i], 1), 3);
        assert_eq!(prev_boundary_by(v.len(), |i| v[i], 3), 1);
    }
}
