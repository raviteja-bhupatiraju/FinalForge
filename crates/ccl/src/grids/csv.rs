//! CSV text for [`StringGrid`] (`SaveToCSVFile` / `LoadFromCSVFile`):
//! fields separated by a delimiter, quoted with `"` when they hold the
//! delimiter, a quote or a line break (RFC 4180).  Handwritten, so a grid
//! does not pull in a CSV crate.

use super::*;

/// Parses CSV `text` into records of fields.  Quoted fields may span lines
/// and double their quotes; `\r\n` and `\n` both end a record.  A final
/// line break does not add an empty record.
pub fn parse_csv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    // A UTF-8 byte order mark is not part of the first cell (CTRLS-27).
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    // Whether anything of the current record was read.
    let mut started = false;
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => {
                quoted = true;
                started = true;
            }
            c if c == delimiter => {
                record.push(std::mem::take(&mut field));
                started = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
                started = false;
            }
            c => {
                field.push(c);
                started = true;
            }
        }
    }
    if started || !field.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

/// One CSV field, quoted when it has to be.
pub fn csv_field(s: &str, delimiter: char) -> String {
    if s.contains(delimiter)
        || s.contains('"')
        || s.contains('\n')
        || s.contains('\r')
        || s.starts_with(' ')
        || s.ends_with(' ')
    {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

impl<K: GridKind> CustomGrid<K>
where
    CustomGrid<K>: Control,
{
    /// The grid as CSV: every column; the fixed rows only `with_header`
    /// (then the first fixed row is the header line).
    pub fn to_csv(&self, delimiter: char, with_header: bool) -> String {
        let first = if with_header {
            self.fixed_rows.saturating_sub(1)
        } else {
            self.fixed_rows
        };
        let mut out = String::new();
        for r in first..self.row_count {
            let line: Vec<String> = (0..self.col_count)
                .map(|c| csv_field(&self.display_text(c, r), delimiter))
                .collect();
            out.push_str(&line.join(&delimiter.to_string()));
            out.push_str("\r\n");
        }
        out
    }
    /// Fills the grid from CSV text: one row per record, the columns as
    /// many as the longest record (with `Columns`, as many as there are).
    /// `with_header`: the first record goes to the last fixed row.
    pub fn load_csv(&mut self, text: &str, delimiter: char, with_header: bool) {
        let records = parse_csv(text, delimiter);
        let header = with_header && self.fixed_rows > 0;
        let data = records.len() - usize::from(header && !records.is_empty());
        if self.columns.is_empty() {
            let cols = records
                .iter()
                .map(Vec::len)
                .max()
                .unwrap_or(1)
                .max(self.fixed_cols + 1);
            self.set_col_count(cols);
        }
        self.set_row_count(self.fixed_rows + data.max(1));
        self.clear();
        let first = if header {
            self.fixed_rows - 1
        } else {
            self.fixed_rows
        };
        for (i, rec) in records.into_iter().enumerate() {
            for (c, v) in rec.into_iter().enumerate().take(self.col_count) {
                self.set_cell(c, first + i, v);
            }
        }
    }
    /// `SaveToCSVFile`.
    pub fn save_to_csv_file(
        &self,
        path: &std::path::Path,
        delimiter: char,
        with_header: bool,
    ) -> std::io::Result<()> {
        crate::fsutil::write_atomic(path, self.to_csv(delimiter, with_header).as_bytes())
    }
    /// `LoadFromCSVFile`.
    pub fn load_from_csv_file(
        &mut self,
        path: &std::path::Path,
        delimiter: char,
        with_header: bool,
    ) -> std::io::Result<()> {
        let text = decode_csv_bytes(&std::fs::read(path)?);
        self.load_csv(&text, delimiter, with_header);
        Ok(())
    }
}

/// File bytes as text: UTF-8 (BOM dropped), UTF-16 with a BOM, else
/// Windows-1252 as Excel's plain "CSV" writes it (CTRLS-27).
fn decode_csv_bytes(b: &[u8]) -> String {
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        return String::from_utf16_lossy(&u);
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        let u: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_be_bytes([p[0], p[1]]))
            .collect();
        return String::from_utf16_lossy(&u);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

/// One Windows-1252 byte as a character.
fn cp1252(c: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{8D}',
        '\u{017D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}',
        '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}',
        '\u{9D}', '\u{017E}', '\u{0178}',
    ];
    match c {
        0x80..=0x9F => HIGH[usize::from(c - 0x80)],
        _ => char::from(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ticket CTRLS-27.
    #[test]
    fn ansi_bytes_and_a_byte_order_mark_are_read() {
        assert_eq!(decode_csv_bytes(b"caf\xe9,1\r\n"), "caf\u{e9},1\r\n");
        assert_eq!(decode_csv_bytes(b"\xef\xbb\xbfa"), "a");
        assert_eq!(parse_csv("\u{feff}\"a\",b", ','), vec![vec!["a", "b"]]);
    }

    #[test]
    fn quotes_delimiters_and_line_breaks() {
        let recs = parse_csv("a,\"b,c\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",,x\n", ',');
        assert_eq!(
            recs,
            vec![vec!["a", "b,c", "say \"hi\""], vec!["two\nlines", "", "x"]]
        );
        assert_eq!(csv_field("a\"b", ','), "\"a\"\"b\"");
        assert_eq!(parse_csv("", ','), Vec::<Vec<String>>::new());
        assert_eq!(parse_csv("a;b", ';'), vec![vec!["a", "b"]]);
    }
}
