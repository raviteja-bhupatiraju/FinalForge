//! `TStrings` – a list of lines with name/value support.
//!
//! Delphi's `TStrings` is an abstract class with many concrete descendants
//! (`TStringList`, `TMemoStrings`, ...).  Here it is a single value type; a
//! control that needs to react to changes (a `Memo` pushing its lines to the
//! native widget) exposes the list through a method that marks the control
//! dirty, instead of subclassing.

use std::fmt;

#[derive(Clone, Debug)]
pub struct Strings {
    items: Vec<String>,
    /// `Objects[i]`: application data per item (a pointer or an index in
    /// Delphi, a `u64` here).  Stored only once one is set; may be shorter
    /// than `items` (missing ones are 0).
    objects: Vec<u64>,
    pub name_value_separator: char,
    pub delimiter: char,
    pub quote_char: char,
}

impl Default for Strings {
    fn default() -> Self {
        Strings {
            items: Vec::new(),
            objects: Vec::new(),
            name_value_separator: '=',
            delimiter: ',',
            quote_char: '"',
        }
    }
}

impl PartialEq for Strings {
    fn eq(&self, o: &Self) -> bool {
        self.items == o.items
            && self.name_value_separator == o.name_value_separator
            && self.delimiter == o.delimiter
            && self.quote_char == o.quote_char
            && (0..self.items.len()).all(|i| self.object(i) == o.object(i))
    }
}

impl Eq for Strings {}

impl Strings {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn from_slice<S: AsRef<str>>(items: &[S]) -> Self {
        Strings {
            items: items.iter().map(|s| s.as_ref().to_string()).collect(),
            ..Default::default()
        }
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn get(&self, index: usize) -> Option<&str> {
        self.items.get(index).map(|s| s.as_str())
    }
    pub fn set(&mut self, index: usize, value: impl Into<String>) {
        if let Some(s) = self.items.get_mut(index) {
            *s = value.into();
        }
    }
    pub fn add(&mut self, value: impl Into<String>) -> usize {
        self.items.push(value.into());
        self.items.len() - 1
    }
    /// `AddObject`: appends an item with its object.
    pub fn add_object(&mut self, value: impl Into<String>, object: u64) -> usize {
        let i = self.add(value);
        self.set_object(i, object);
        i
    }
    /// `InsertObject`.
    pub fn insert_object(&mut self, index: usize, value: impl Into<String>, object: u64) {
        let index = index.min(self.items.len());
        self.insert(index, value);
        self.set_object(index, object);
    }
    /// `Objects[i]`; 0 when none was set.
    pub fn object(&self, index: usize) -> u64 {
        self.objects.get(index).copied().unwrap_or(0)
    }
    /// `Objects[i] := v`.
    pub fn set_object(&mut self, index: usize, object: u64) {
        if index >= self.items.len() {
            return;
        }
        if self.objects.len() <= index {
            if object == 0 {
                return;
            }
            self.objects.resize(index + 1, 0);
        }
        self.objects[index] = object;
    }
    /// `IndexOfObject`.
    pub fn index_of_object(&self, object: u64) -> Option<usize> {
        (0..self.items.len()).find(|i| self.object(*i) == object)
    }
    /// The index at which `value` goes in a sorted list (after equal ones),
    /// comparing as [`Strings::sort`] does.
    pub fn sorted_position(&self, value: &str) -> usize {
        self.items.partition_point(|s| cmp_folded(s, value).is_le())
    }
    /// `AddStrings`: appends `other`'s items with their objects.
    pub fn add_strings(&mut self, other: &Strings) {
        let base = self.items.len();
        self.items.extend(other.items.iter().cloned());
        for (i, &o) in other.objects.iter().enumerate() {
            self.set_object(base + i, o);
        }
    }
    pub fn insert(&mut self, index: usize, value: impl Into<String>) {
        let index = index.min(self.items.len());
        self.items.insert(index, value.into());
        if index < self.objects.len() {
            self.objects.insert(index, 0);
        }
    }
    pub fn delete(&mut self, index: usize) -> Option<String> {
        if index < self.items.len() {
            if index < self.objects.len() {
                self.objects.remove(index);
            }
            Some(self.items.remove(index))
        } else {
            None
        }
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.objects.clear();
    }
    pub fn exchange(&mut self, a: usize, b: usize) {
        if a < self.items.len() && b < self.items.len() {
            self.items.swap(a, b);
            if !self.objects.is_empty() {
                self.objects.resize(self.items.len(), 0);
                self.objects.swap(a, b);
            }
        }
    }
    pub fn index_of(&self, value: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|s| s.eq_ignore_ascii_case(value))
    }
    pub fn iter(&self) -> std::slice::Iter<'_, String> {
        self.items.iter()
    }
    pub fn as_slice(&self) -> &[String] {
        &self.items
    }
    pub fn to_vec(&self) -> Vec<String> {
        self.items.clone()
    }
    /// Replaces the items; the objects are dropped.
    pub fn set_from_vec(&mut self, v: Vec<String>) {
        self.items = v;
        self.objects.clear();
    }
    /// Sorts case-insensitively (stable); the objects move with their items.
    pub fn sort(&mut self) {
        self.custom_sort(cmp_folded);
    }
    /// `CustomSort`: sorts by `cmp` (stable); the objects move with their
    /// items.
    pub fn custom_sort(&mut self, mut cmp: impl FnMut(&str, &str) -> std::cmp::Ordering) {
        if self.objects.is_empty() {
            self.items.sort_by(|a, b| cmp(a, b));
            return;
        }
        self.objects.resize(self.items.len(), 0);
        let mut pairs: Vec<(String, u64)> = std::mem::take(&mut self.items)
            .into_iter()
            .zip(std::mem::take(&mut self.objects))
            .collect();
        pairs.sort_by(|a, b| cmp(&a.0, &b.0));
        (self.items, self.objects) = pairs.into_iter().unzip();
    }

    /// `Text`: all lines joined with `\n` (plus a trailing newline, like
    /// Delphi).
    pub fn text(&self) -> String {
        let mut s = self.items.join("\n");
        if !self.items.is_empty() {
            s.push('\n');
        }
        s
    }
    pub fn set_text(&mut self, text: &str) {
        self.objects.clear();
        self.items = text
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
    }

    // ---- name/value pairs ---------------------------------------------

    pub fn names(&self) -> impl Iterator<Item = &str> {
        let sep = self.name_value_separator;
        self.items
            .iter()
            .filter_map(move |s| s.split_once(sep).map(|(n, _)| n))
    }
    pub fn index_of_name(&self, name: &str) -> Option<usize> {
        let sep = self.name_value_separator;
        self.items.iter().position(|s| match s.split_once(sep) {
            Some((n, _)) => n.eq_ignore_ascii_case(name),
            None => false,
        })
    }
    pub fn value(&self, name: &str) -> Option<&str> {
        let i = self.index_of_name(name)?;
        self.items[i]
            .split_once(self.name_value_separator)
            .map(|(_, v)| v)
    }
    pub fn set_value(&mut self, name: &str, value: &str) {
        let line = format!("{name}{}{value}", self.name_value_separator);
        match self.index_of_name(name) {
            Some(i) => self.items[i] = line,
            None => self.items.push(line),
        }
    }

    // ---- delimited text -----------------------------------------------

    /// `CommaText`: items joined by the delimiter, quoting as needed.
    pub fn comma_text(&self) -> String {
        self.items
            .iter()
            .map(|s| {
                if s.is_empty()
                    || s.contains(self.delimiter)
                    || s.contains(self.quote_char)
                    || s.chars().any(|c| c <= ' ')
                {
                    let q = self.quote_char.to_string();
                    format!("{q}{}{q}", s.replace(self.quote_char, &q.repeat(2)))
                } else {
                    s.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(&self.delimiter.to_string())
    }
    /// `CommaText := text` (non-strict `DelimitedText`): items are split at
    /// the delimiter and at unquoted blanks, as in Delphi (`a b,c` is three
    /// items); a trailing delimiter adds an empty item.
    pub fn set_comma_text(&mut self, text: &str) {
        self.items.clear();
        self.objects.clear();
        let blank = |c: char| c <= ' ';
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() && blank(chars[i]) {
            i += 1;
        }
        while i < chars.len() {
            let mut item = String::new();
            if chars[i] == self.quote_char {
                i += 1;
                while i < chars.len() {
                    if chars[i] == self.quote_char {
                        if chars.get(i + 1) == Some(&self.quote_char) {
                            item.push(self.quote_char);
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    item.push(chars[i]);
                    i += 1;
                }
            } else {
                while i < chars.len() && !blank(chars[i]) && chars[i] != self.delimiter {
                    item.push(chars[i]);
                    i += 1;
                }
            }
            self.items.push(item);
            while i < chars.len() && blank(chars[i]) {
                i += 1;
            }
            if i < chars.len() && chars[i] == self.delimiter {
                i += 1;
                if i == chars.len() {
                    self.items.push(String::new());
                }
                while i < chars.len() && blank(chars[i]) {
                    i += 1;
                }
            }
        }
    }

    pub fn load_from_file(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let s = std::fs::read_to_string(path)?;
        self.set_text(&s);
        Ok(())
    }
    pub fn save_to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.text())
    }
}

/// Compares as `a.to_lowercase().cmp(&b.to_lowercase())` does, without
/// allocating (UTF-8 byte order is code point order).
fn cmp_folded(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

impl fmt::Display for Strings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

impl<'a> IntoIterator for &'a Strings {
    type Item = &'a String;
    type IntoIter = std::slice::Iter<'a, String>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

impl From<Vec<String>> for Strings {
    fn from(v: Vec<String>) -> Self {
        Strings {
            items: v,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_value_pairs_replace_by_case_insensitive_name() {
        let mut s = Strings::new();
        s.set_value("Left", "10");
        s.set_value("Top", "20");
        s.set_value("Left", "30");
        assert_eq!(s.count(), 2);
        assert_eq!(s.value("left"), Some("30"));
        assert_eq!(s.names().collect::<Vec<_>>(), vec!["Left", "Top"]);
    }

    #[test]
    fn comma_text_roundtrip() {
        let s = Strings::from_slice(&["plain", "has space", "quote\"d", ""]);
        let ct = s.comma_text();
        assert_eq!(ct, "plain,\"has space\",\"quote\"\"d\",\"\"");
        let mut t = Strings::new();
        t.set_comma_text(&ct);
        assert_eq!(t, s);
        t.set_comma_text("a b, c,,\"d e\",");
        assert_eq!(t.to_vec(), vec!["a", "b", "c", "", "d e", ""]);
    }

    #[test]
    fn objects_follow_their_items() {
        let mut s = Strings::from_slice(&["b", "c"]);
        s.add_object("a", 7);
        s.insert(0, "z");
        assert_eq!(s.object(3), 7);
        s.sort();
        assert_eq!(s.to_vec(), vec!["a", "b", "c", "z"]);
        assert_eq!(s.object(0), 7);
        assert_eq!(s.index_of_object(7), Some(0));
        s.exchange(0, 3);
        assert_eq!(s.object(3), 7);
        s.delete(0);
        assert_eq!(s.object(2), 7);
        assert_eq!(s, {
            let mut t = Strings::from_slice(&["b", "c", "a"]);
            t.set_object(2, 7);
            t
        });
        assert_eq!(s.sorted_position("bb"), 1);
        let mut t = Strings::from_slice(&["x"]);
        t.add_strings(&s);
        assert_eq!(t.object(3), 7);
        assert_eq!(cmp_folded("ABc", "abd"), std::cmp::Ordering::Less);
    }

    #[test]
    fn text_splits_any_line_break_and_joins_with_newlines() {
        let mut s = Strings::new();
        s.set_text("a\r\nb\nc");
        assert_eq!(s.to_vec(), vec!["a", "b", "c"]);
        assert_eq!(s.text(), "a\nb\nc\n");
    }
}
