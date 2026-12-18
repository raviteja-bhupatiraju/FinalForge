//! Data import: delimited text, JSON, JSON lines, Excel workbooks and SQL scripts to an
//! existing or a new table.  Reading ([`read_delimited`], [`read_json`], [`read_xlsx`])
//! gives a [`Table`] of text; [`infer_columns`] guesses the column types for a new table;
//! [`import_table`] writes the rows in batches in one of the modes of [`Mode`], with the error
//! policy of [`OnError`].

use std::io::Read;
use std::path::Path;

use super::{CANCELLED, Db, Progress, Report, begin_sql, kind_of_decl, literal, quote_name};
use crate::sqlrun::result::{Cell, ColKind};
use crate::sqltools::ddl::{self, ColumnDef, TableDef};
use crate::sqltools::dialect::Dialect;

/// What a file held: a header and rows of text (`None`: no value).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    /// SQL-17: per row and cell, whether a delimited source wrote the field in quotes (a quoted
    /// field is text, never a NULL token).  Empty or short for sources without quoting.
    pub quoted: Vec<Vec<bool>>,
}

impl Table {
    /// The cell was written in quotes in a delimited source.
    pub fn is_quoted(&self, row: usize, col: usize) -> bool {
        self.quoted
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .unwrap_or(false)
    }

    /// Every row has as many cells as there are columns.
    fn square(mut self) -> Table {
        let n = self.columns.len();
        for r in &mut self.rows {
            r.resize(n, None);
        }
        self
    }
}

/// The text of a file's bytes: a byte order mark decides, else UTF-8 when it is, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// The separator a delimited text uses: the one of `, ; tab |` that gives the most columns,
/// the same in the first lines.
pub fn detect_delimiter(text: &str) -> char {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(8)
        .collect();
    let mut best = (',', 0usize);
    for sep in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| count_outside_quotes(l, sep)).collect();
        let Some(&first) = counts.first() else {
            continue;
        };
        let consistent = first > 0 && counts.iter().all(|&c| c == first);
        let score = if consistent {
            first * 100
        } else {
            counts.iter().copied().min().unwrap_or(0)
        };
        if score > best.1 {
            best = (sep, score);
        }
    }
    best.0
}

fn count_outside_quotes(line: &str, sep: char) -> usize {
    let mut inq = false;
    let mut n = 0;
    for c in line.chars() {
        if c == '"' {
            inq = !inq;
        } else if c == sep && !inq {
            n += 1;
        }
    }
    n
}

/// Delimited text: `quote` doubled inside a quoted field, newlines allowed inside quotes.
/// `header`: the first line names the columns (else `column1`, `column2`...).  An empty
/// unquoted field is no value; an empty quoted one is the empty text.
pub fn read_delimited(text: &str, delimiter: char, quote: char, header: bool) -> Table {
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    let mut quoted_rows: Vec<Vec<bool>> = Vec::new();
    let mut row: Vec<Option<String>> = Vec::new();
    let mut row_q: Vec<bool> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut inq = false;
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let mut any = false;
    let end_field = |row: &mut Vec<Option<String>>,
                     row_q: &mut Vec<bool>,
                     field: &mut String,
                     quoted: &mut bool| {
        let v = std::mem::take(field);
        row.push(if v.is_empty() && !*quoted {
            None
        } else {
            Some(v)
        });
        row_q.push(*quoted);
        *quoted = false;
    };
    while let Some(c) = chars.next() {
        any = true;
        if inq {
            if c == quote {
                if chars.peek() == Some(&quote) {
                    field.push(quote);
                    chars.next();
                } else {
                    inq = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == quote && field.is_empty() && !quoted {
            inq = true;
            quoted = true;
        } else if c == delimiter {
            end_field(&mut row, &mut row_q, &mut field, &mut quoted);
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            end_field(&mut row, &mut row_q, &mut field, &mut quoted);
            // SQL-29: in a one-column file an empty line is a row (a NULL value).
            let one_column = rows.first().is_some_and(|r| r.len() == 1);
            let blank = row.len() == 1 && row[0].is_none() && !one_column;
            if !blank {
                rows.push(std::mem::take(&mut row));
                quoted_rows.push(std::mem::take(&mut row_q));
            } else {
                row.clear();
                row_q.clear();
            }
        } else {
            field.push(c);
        }
    }
    if any && (!field.is_empty() || quoted || !row.is_empty()) {
        end_field(&mut row, &mut row_q, &mut field, &mut quoted);
        rows.push(row);
        quoted_rows.push(row_q);
    }
    // SQL-29: blank lines at the end of the file are no rows.
    while rows.len() > 1
        && rows.last().is_some_and(|r| r.len() == 1 && r[0].is_none())
        && rows.first().is_some_and(|r| r.len() == 1)
    {
        rows.pop();
        quoted_rows.pop();
    }
    build_table(rows, quoted_rows, header)
}

/// The 1-based line where a quoted field was opened and never closed, if the text ends inside
/// one (SQL-29).
fn unclosed_quote_line(text: &str, delimiter: char, quote: char) -> Option<usize> {
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let (mut line, mut open_line) = (1usize, 0usize);
    let (mut inq, mut at_start) = (false, true);
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if inq {
            if c == quote {
                if chars.peek() == Some(&quote) {
                    chars.next();
                } else {
                    inq = false;
                }
            }
            continue;
        }
        if c == quote && at_start {
            inq = true;
            open_line = line;
        }
        at_start = c == delimiter || c == '\n' || c == '\r';
    }
    inq.then_some(open_line)
}

/// Like [`read_delimited`], but an input that ends inside a quoted field is an error naming
/// the line where the quote was opened (SQL-29).
pub fn read_delimited_checked(
    text: &str,
    delimiter: char,
    quote: char,
    header: bool,
) -> Result<Table, String> {
    if let Some(n) = unclosed_quote_line(text, delimiter, quote) {
        return Err(format!("line {n}: a quoted field is not closed"));
    }
    Ok(read_delimited(text, delimiter, quote, header))
}

fn build_table(
    mut rows: Vec<Vec<Option<String>>>,
    mut quoted: Vec<Vec<bool>>,
    header: bool,
) -> Table {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns: Vec<String> = if header && !rows.is_empty() {
        let h = rows.remove(0);
        if !quoted.is_empty() {
            quoted.remove(0);
        }
        unique_names(
            (0..width)
                .map(|i| {
                    h.get(i)
                        .cloned()
                        .flatten()
                        .unwrap_or_default()
                        .trim()
                        .to_string()
                })
                .collect(),
        )
    } else {
        (1..=width).map(|i| format!("column{i}")).collect()
    };
    Table {
        columns,
        rows,
        quoted,
    }
    .square()
}

/// Column names that are not empty and not repeated (a repeat gets `_2`, `_3`...).
pub fn unique_names(names: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (i, n) in names.into_iter().enumerate() {
        let base = if n.is_empty() {
            format!("column{}", i + 1)
        } else {
            n
        };
        let mut name = base.clone();
        let mut k = 2;
        while seen.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            name = format!("{base}_{k}");
            k += 1;
        }
        seen.push(name.clone());
        out.push(name);
    }
    out
}

fn json_text(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

/// JSON: an array of objects (the columns are the keys, in order of appearance), an array of
/// arrays (first one the header), one object, or lines of objects.
pub fn read_json(text: &str) -> Result<Table, String> {
    let t = text.trim_start_matches('\u{feff}').trim();
    let values: Vec<serde_json::Value> = match serde_json::from_str::<serde_json::Value>(t) {
        Ok(serde_json::Value::Array(a)) => a,
        Ok(v @ serde_json::Value::Object(_)) => vec![v],
        Ok(_) => return Err("the JSON is neither an array nor an object".into()),
        Err(first) => {
            let mut v = Vec::new();
            for (n, line) in t.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
                v.push(
                    serde_json::from_str::<serde_json::Value>(line).map_err(|e| {
                        if n == 0 {
                            format!("not valid JSON: {first}")
                        } else {
                            format!("line {}: {e}", n + 1)
                        }
                    })?,
                );
            }
            v
        }
    };
    if values.iter().all(|v| v.is_array()) && !values.is_empty() {
        let rows: Vec<Vec<Option<String>>> = values
            .iter()
            .map(|r| {
                r.as_array()
                    .map(|a| a.iter().map(json_text).collect())
                    .unwrap_or_default()
            })
            .collect();
        return Ok(build_table(rows, Vec::new(), true));
    }
    let mut columns: Vec<String> = Vec::new();
    for v in &values {
        let serde_json::Value::Object(o) = v else {
            return Err("an array of JSON objects (or of arrays) is expected".into());
        };
        for k in o.keys() {
            if !columns.iter().any(|c| c == k) {
                columns.push(k.clone());
            }
        }
    }
    let rows = values
        .iter()
        .map(|v| {
            let o = v.as_object();
            columns
                .iter()
                .map(|c| o.and_then(|o| o.get(c)).and_then(json_text))
                .collect()
        })
        .collect();
    Ok(Table {
        columns,
        rows,
        ..Table::default()
    })
}

fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(e) = tail.find(';').filter(|e| *e <= 10) {
            let ent = &tail[1..e];
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => ent
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            if let Some(c) = ch {
                out.push(c);
                rest = &tail[e + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// The text of all `<t>` elements in `xml` (one `<si>` or `<is>`).
fn all_t(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<t") {
        let after = &rest[i + 2..];
        // `<t>` or `<t xml:space="preserve">`, not `<tr` or `<tc`.
        if !after.starts_with('>') && !after.starts_with(' ') {
            rest = after;
            continue;
        }
        let Some(open_end) = after.find('>') else {
            break;
        };
        if after[..open_end].ends_with('/') {
            rest = &after[open_end + 1..];
            continue;
        }
        let body = &after[open_end + 1..];
        let Some(close) = body.find("</t>") else {
            break;
        };
        out.push_str(&unescape_xml(&body[..close]));
        rest = &body[close + 4..];
    }
    out
}

/// The 0-based column of a cell reference (`C7` is 2).
/// `None` past Excel's last column (`XFD`): a broken or hostile file must not make a row of
/// millions of cells.
fn column_of(reference: &str) -> Option<usize> {
    const MAX_COLUMNS: usize = 16_384;
    let mut n = 0usize;
    for c in reference.chars().take_while(char::is_ascii_alphabetic) {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
        if n > MAX_COLUMNS {
            return None;
        }
    }
    Some(n.saturating_sub(1))
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let i = tag.find(&key)? + key.len();
    let rest = &tag[i..];
    Some(&rest[..rest.find('"')?])
}

/// The sheets of a workbook in tab order: `(name, relationship id)`.
fn workbook_sheets(wb: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = wb;
    while let Some(i) = rest.find("<sheet ") {
        let tag_end = rest[i..].find('>').map(|e| i + e).unwrap_or(rest.len());
        let tag = &rest[i..tag_end];
        if let Some(n) = attr(tag, "name") {
            out.push((
                unescape_xml(n),
                attr(tag, "r:id").unwrap_or_default().to_string(),
            ));
        }
        rest = &rest[tag_end..];
    }
    out
}

/// The sheet names of a workbook, in order.
pub fn xlsx_sheets(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not an Excel workbook: {e}"))?;
    let wb = read_part(&mut zip, "xl/workbook.xml")?;
    Ok(workbook_sheets(&wb).into_iter().map(|(n, _)| n).collect())
}

/// The part (path inside the zip) of each sheet, in workbook order, found through
/// `xl/_rels/workbook.xml.rels`: the names of the parts say nothing about the tab order
/// (SQL-18).  `None` when the workbook has no relationships part.
fn sheet_parts(zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>) -> Option<Vec<(String, String)>> {
    let wb = read_part(zip, "xl/workbook.xml").ok()?;
    let rels = read_part(zip, "xl/_rels/workbook.xml.rels").ok()?;
    let mut targets: Vec<(String, String)> = Vec::new();
    let mut rest = rels.as_str();
    while let Some(i) = rest.find("<Relationship ") {
        let tag_end = rest[i..].find('>').map(|e| i + e).unwrap_or(rest.len());
        let tag = &rest[i..tag_end];
        if let (Some(id), Some(t)) = (attr(tag, "Id"), attr(tag, "Target")) {
            targets.push((id.to_string(), t.to_string()));
        }
        rest = &rest[tag_end..];
    }
    let mut out = Vec::new();
    for (name, rid) in workbook_sheets(&wb) {
        let target = &targets.iter().find(|(id, _)| *id == rid)?.1;
        let part = match target.strip_prefix('/') {
            Some(abs) => abs.to_string(),
            None => format!("xl/{target}"),
        };
        out.push((name, part));
    }
    Some(out)
}

/// The most a part of a workbook may hold once unzipped.
const MAX_PART_BYTES: u64 = 512 * 1024 * 1024;

fn read_part(
    zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    name: &str,
) -> Result<String, String> {
    let f = zip
        .by_name(name)
        .map_err(|_| format!("the workbook has no {name}"))?;
    let mut s = String::new();
    // One byte over the cap tells a part that is too large from one that just fits.
    let n = f
        .take(MAX_PART_BYTES + 1)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    if n as u64 > MAX_PART_BYTES {
        return Err(
            "the workbook is too large to import (a sheet is over 512 MB uncompressed)".into(),
        );
    }
    Ok(s)
}

/// The start of the next `<c ...>`, `<c>` or `<c/>` in `s` (not `<col`, `<cols`).
fn find_cell(s: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find("<c") {
        let at = from + i;
        if matches!(s.as_bytes().get(at + 2), Some(b' ' | b'>' | b'/')) {
            return Some(at);
        }
        from = at + 2;
    }
    None
}

/// One sheet (0-based) of an Excel workbook.  Dates stay the numbers Excel stores.
pub fn read_xlsx(bytes: &[u8], sheet: usize, header: bool) -> Result<Table, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not an Excel workbook: {e}"))?;
    let shared: Vec<String> = match read_part(&mut zip, "xl/sharedStrings.xml") {
        Ok(x) => {
            let mut v = Vec::new();
            let mut rest = x.as_str();
            while let Some(i) = rest.find("<si") {
                let after = &rest[i + 3..];
                if !after.starts_with('>') && !after.starts_with(' ') && !after.starts_with('/') {
                    rest = after;
                    continue;
                }
                let end = after.find("</si>").unwrap_or(after.len());
                v.push(all_t(&after[..end]));
                rest = &after[end..];
            }
            v
        }
        Err(_) => Vec::new(),
    };
    // The part the workbook's relationships name for the sheet; without them, the sheet-th
    // `sheetN.xml` and then the sheet-th worksheet part by name.
    let wanted = match sheet_parts(&mut zip) {
        Some(parts) => parts
            .get(sheet)
            .map(|(_, p)| p.clone())
            .ok_or_else(|| format!("the workbook has no sheet {}", sheet + 1))?,
        None => format!("xl/worksheets/sheet{}.xml", sheet + 1),
    };
    let xml = match read_part(&mut zip, &wanted) {
        Ok(x) => x,
        Err(_) => {
            // Sheets need not be numbered in order: the sheet-th worksheet file by name.
            let mut names: Vec<String> = Vec::new();
            for i in 0..zip.len() {
                if let Ok(f) = zip.by_index(i)
                    && let Ok(n) = f.name()
                    && n.starts_with("xl/worksheets/")
                    && n.ends_with(".xml")
                {
                    names.push(n.to_string());
                }
            }
            names.sort();
            let name = names
                .get(sheet)
                .cloned()
                .ok_or_else(|| format!("the workbook has no sheet {}", sheet + 1))?;
            read_part(&mut zip, &name)?
        }
    };
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    let mut rest = xml.as_str();
    while let Some(i) = rest.find("<row") {
        let after = &rest[i + 4..];
        if !after.starts_with(' ') && !after.starts_with('>') {
            rest = after;
            continue;
        }
        let end = after.find("</row>").unwrap_or(after.len());
        let body = &after[..end];
        let mut cells: Vec<Option<String>> = Vec::new();
        let mut c = body;
        while let Some(j) = find_cell(c) {
            let tag_end = c[j..].find('>').map(|e| j + e).unwrap_or(c.len());
            let tag = &c[j..tag_end];
            let self_closed = tag.ends_with('/');
            let (inner, next) = if self_closed {
                ("", &c[(tag_end + 1).min(c.len())..])
            } else {
                let close = c[tag_end..]
                    .find("</c>")
                    .map(|e| tag_end + e)
                    .unwrap_or(c.len());
                (
                    &c[(tag_end + 1).min(close)..close],
                    &c[(close + 4).min(c.len())..],
                )
            };
            let col = attr(tag, "r").and_then(column_of).unwrap_or(cells.len());
            let kind = attr(tag, "t").unwrap_or("n");
            let value = match kind {
                "s" => inner
                    .split("<v>")
                    .nth(1)
                    .and_then(|v| v.split("</v>").next())
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .and_then(|i| shared.get(i).cloned()),
                "inlineStr" => Some(all_t(inner)),
                "b" => inner
                    .split("<v>")
                    .nth(1)
                    .and_then(|v| v.split("</v>").next())
                    .map(|v| {
                        if v.trim() == "1" {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        }
                    }),
                "e" => None,
                _ => inner
                    .split("<v>")
                    .nth(1)
                    .and_then(|v| v.split("</v>").next())
                    .map(|v| unescape_xml(v.trim())),
            };
            if cells.len() <= col {
                cells.resize(col + 1, None);
            }
            cells[col] = value.filter(|v| !v.is_empty());
            c = next;
        }
        rows.push(cells);
        rest = &after[end.min(after.len())..];
    }
    Ok(build_table(rows, Vec::new(), header))
}

/// How a file is read, from its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Delimited,
    Json,
    Xlsx,
    SqlScript,
    Parquet,
}

impl Source {
    pub fn of_path(path: &Path) -> Option<Source> {
        match path
            .extension()?
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str()
        {
            "csv" | "tsv" | "txt" | "tab" | "psv" => Some(Source::Delimited),
            "json" | "jsonl" | "ndjson" => Some(Source::Json),
            "xlsx" => Some(Source::Xlsx),
            "sql" => Some(Source::SqlScript),
            "parquet" => Some(Source::Parquet),
            _ => None,
        }
    }
}

/// Reads `path` as a [`Table`] (the first sheet of a workbook; delimiter detected).
pub fn read_file(path: &Path, header: bool) -> Result<Table, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match Source::of_path(path) {
        Some(Source::Json) => read_json(&decode(&bytes)),
        Some(Source::Xlsx) => read_xlsx(&bytes, 0, header),
        Some(Source::SqlScript | Source::Parquet) => Err("this file is not a table of rows: run it as a script, or import it with the Parquet / script commands".into()),
        _ => {
            let text = decode(&bytes);
            let delim = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv") || e.eq_ignore_ascii_case("tab")) { '\t' } else { detect_delimiter(&text) };
            read_delimited_checked(&text, delim, '"', header)
        }
    }
}

// ---- column types -----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Guess {
    Empty,
    Bool,
    Int,
    BigInt,
    Float,
    Date,
    DateTime,
    Uuid,
    Text,
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit())
        && (1..=12).contains(&s[5..7].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u32>().unwrap_or(0))
}

fn is_datetime(s: &str) -> bool {
    // `get`: the 10th byte may be inside a character of a text that is no date.
    if s.len() < 16 || !s.get(..10).is_some_and(is_date) || !matches!(s.as_bytes()[10], b' ' | b'T')
    {
        return false;
    }
    let t = s[11..].trim_end_matches('Z');
    let t = t.split(['+']).next().unwrap_or(t);
    let t = if let Some(i) = t.rfind('-') {
        if i > 4 { &t[..i] } else { t }
    } else {
        t
    };
    let main = t.split('.').next().unwrap_or(t);
    let parts: Vec<&str> = main.split(':').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_digit()))
}

fn guess_of(s: &str) -> Guess {
    let t = s.trim();
    if t.is_empty() {
        return Guess::Empty;
    }
    if matches!(t.to_ascii_lowercase().as_str(), "true" | "false") {
        return Guess::Bool;
    }
    let lead_zero =
        t.len() > 1 && t.starts_with('0') && !t.starts_with("0.") && !t.starts_with("0,");
    // SQL-27: `+49151...` is a phone number, not an integer.
    if t.starts_with('+') {
        return Guess::Text;
    }
    let digits = t.strip_prefix('-').unwrap_or(t);
    if !lead_zero && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        return match t.parse::<i64>() {
            Ok(v) if i32::try_from(v).is_ok() => Guess::Int,
            Ok(_) => Guess::BigInt,
            Err(_) => Guess::Text,
        };
    }
    if !lead_zero
        && t.parse::<f64>().is_ok_and(f64::is_finite)
        && t.chars().any(|c| c.is_ascii_digit())
        && !t.contains(['e', 'E'])
        && !t.eq_ignore_ascii_case("infinity")
    {
        return Guess::Float;
    }
    if is_date(t) {
        return Guess::Date;
    }
    if is_datetime(t) {
        return Guess::DateTime;
    }
    if super::util::is_uuid(t) {
        return Guess::Uuid;
    }
    Guess::Text
}

fn widen(a: Guess, b: Guess) -> Guess {
    use Guess::*;
    match (a, b) {
        (x, y) if x == y => x,
        (Empty, y) => y,
        (x, Empty) => x,
        (Int, BigInt) | (BigInt, Int) => BigInt,
        (Int | BigInt, Float) | (Float, Int | BigInt) => Float,
        (Date, DateTime) | (DateTime, Date) => DateTime,
        _ => Text,
    }
}

/// Column definitions for a new table that holds `t`, typed from the values (the types are
/// written the way `dialect` writes them) and named as the file names its columns.
pub fn infer_columns(t: &Table, dialect: Dialect, null_tokens: &[String]) -> Vec<ColumnDef> {
    // SQL-17: a field written in quotes is text, never a NULL token.
    let is_null = |v: &Option<String>, quoted: bool| match v {
        None => true,
        Some(s) => !quoted && null_tokens.iter().any(|n| n == s),
    };
    t.columns
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut g = Guess::Empty;
            let mut nullable = false;
            let mut longest = 0usize;
            for (ri, r) in t.rows.iter().enumerate() {
                match r.get(i) {
                    Some(v) if !is_null(v, t.is_quoted(ri, i)) => {
                        let s = v.as_deref().unwrap_or("");
                        if ri < 20_000 {
                            longest = longest.max(s.chars().count());
                        }
                        g = widen(g, guess_of(s));
                    }
                    _ => nullable = true,
                }
            }
            let pg = match g {
                Guess::Empty | Guess::Text => {
                    if matches!(dialect, Dialect::MySql) && longest <= 255 && g == Guess::Text {
                        "varchar(255)".to_string()
                    } else {
                        "text".to_string()
                    }
                }
                Guess::Bool => "boolean".into(),
                Guess::Int => "integer".into(),
                Guess::BigInt => "bigint".into(),
                Guess::Float => "double precision".into(),
                Guess::Date => "date".into(),
                Guess::DateTime => "timestamp".into(),
                Guess::Uuid => "uuid".into(),
            };
            let mut c = ColumnDef::new(name, &ddl::convert_type(Dialect::Postgres, dialect, &pg));
            c.nullable = nullable || t.rows.is_empty();
            c
        })
        .collect()
}

/// A new table's definition for `t`.
pub fn new_table_def(name: &str, t: &Table, dialect: Dialect, null_tokens: &[String]) -> TableDef {
    let mut def = TableDef::new(name);
    def.columns = infer_columns(t, dialect, null_tokens);
    def
}

// ---- dates ---------------------------------------------------------------------------------

/// Reads `text` by a pattern of `%Y %m %d %H %M %S` (and literal characters) and writes it as
/// `YYYY-MM-DD` or `YYYY-MM-DD HH:MM:SS`.
pub fn convert_date(text: &str, pattern: &str) -> Option<String> {
    let (mut y, mut mo, mut d, mut h, mut mi, mut s) =
        (None, None, None, None::<u32>, None::<u32>, None::<u32>);
    let mut t = text.trim();
    let mut p = pattern.chars().peekable();
    while let Some(c) = p.next() {
        if c == '%' {
            let f = p.next()?;
            let width = if f == 'Y' { 4 } else { 2 };
            let n = t
                .chars()
                .take(width)
                .take_while(char::is_ascii_digit)
                .count();
            if n == 0 || (f == 'Y' && n != 4) {
                return None;
            }
            let v: u32 = t[..n].parse().ok()?;
            t = &t[n..];
            match f {
                'Y' => y = Some(v),
                'm' => mo = Some(v),
                'd' => d = Some(v),
                'H' => h = Some(v),
                'M' => mi = Some(v),
                'S' => s = Some(v),
                _ => return None,
            }
        } else {
            t = t.strip_prefix(c)?;
        }
    }
    if !t.is_empty() {
        return None;
    }
    let (y, mo, d) = (y?, mo?, d?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    Some(match h {
        Some(h) => format!(
            "{y:04}-{mo:02}-{d:02} {h:02}:{:02}:{:02}",
            mi.unwrap_or(0),
            s.unwrap_or(0)
        ),
        None => format!("{y:04}-{mo:02}-{d:02}"),
    })
}

// ---- writing ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `INSERT`; a duplicate is an error.
    Insert,
    /// `INSERT`, a row whose key exists is left alone.
    SkipDuplicates,
    /// `INSERT`, a row whose key exists replaces its columns.
    Upsert,
    /// `UPDATE` rows whose key exists; the others are not written.
    UpdateOnly,
    /// `DELETE` everything first, then `INSERT`.
    ReplaceAll,
}

impl Mode {
    pub const ALL: [Mode; 5] = [
        Mode::Insert,
        Mode::SkipDuplicates,
        Mode::Upsert,
        Mode::UpdateOnly,
        Mode::ReplaceAll,
    ];

    pub fn caption(self) -> &'static str {
        match self {
            Mode::Insert => "Insert (a duplicate is an error)",
            Mode::SkipDuplicates => "Insert, skip rows whose key exists",
            Mode::Upsert => "Insert or update (by key)",
            Mode::UpdateOnly => "Update existing rows only (by key)",
            Mode::ReplaceAll => "Empty the table first, then insert",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnError {
    /// The import stops (and is rolled back when it is atomic).
    Stop,
    /// A row that cannot be written is logged and skipped.
    Skip,
}

#[derive(Clone, Debug)]
pub struct ImportPlan {
    /// The table to write (as the explorer names it).
    pub table: String,
    /// A table to create first.
    pub create: Option<TableDef>,
    /// `(index of the column in the file, name of the column in the table)`.
    pub mapping: Vec<(usize, String)>,
    /// The declared type of each mapped column, for quoting; empty: all text.
    pub target_types: Vec<String>,
    pub mode: Mode,
    /// The key columns of the table (by name) for the modes that need one.
    pub key: Vec<String>,
    pub batch: usize,
    pub on_error: OnError,
    /// Values that mean `NULL` (`NULL`, `\N`, `NA`...); an unquoted empty field always does.
    pub null_tokens: Vec<String>,
    /// All in one transaction.
    pub atomic: bool,
    /// How dates in the file are written (`%d/%m/%Y`); dates are ISO when `None`.
    pub date_format: Option<String>,
}

impl ImportPlan {
    pub fn new(table: &str, mapping: Vec<(usize, String)>) -> ImportPlan {
        ImportPlan {
            table: table.into(),
            create: None,
            mapping,
            target_types: Vec::new(),
            mode: Mode::Insert,
            key: Vec::new(),
            batch: 200,
            on_error: OnError::Stop,
            null_tokens: Vec::new(),
            atomic: true,
            date_format: None,
        }
    }

    /// The mapping that sends each column of the file to the table column of the same name
    /// (case ignored); the columns the table lacks are left out.
    pub fn map_by_name(file_columns: &[String], table_columns: &[String]) -> Vec<(usize, String)> {
        file_columns
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                table_columns
                    .iter()
                    .find(|t| t.eq_ignore_ascii_case(f))
                    .map(|t| (i, t.clone()))
            })
            .collect()
    }
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub read: usize,
    pub written: usize,
    pub skipped: usize,
    /// `row 17: the engine's message`, the first 200.
    pub errors: Vec<String>,
    /// What the run left out or changed on purpose (a script's own `BEGIN` / `COMMIT` while it
    /// ran in one transaction).
    pub notes: Vec<String>,
}

fn value_cell(plan: &ImportPlan, ty: &str, v: &Option<String>, quoted: bool) -> Cell {
    let Some(s) = v else { return Cell::null() };
    if !quoted && plan.null_tokens.iter().any(|n| n == s) {
        return Cell::null();
    }
    let lower = ty.to_ascii_lowercase();
    if let Some(fmt) = &plan.date_format
        && (lower.contains("date") || lower.contains("time"))
        && let Some(iso) = convert_date(s, fmt)
    {
        return Cell::text(iso);
    }
    // A number may carry blanks; a bool may be a word.
    Cell::text(if kind_of_decl(ty) == ColKind::Number {
        s.trim().to_string()
    } else {
        s.clone()
    })
}

/// Writes `t` to the table as `plan` says.  `Err(CANCELLED)` when `report` said stop.
pub fn import_table(
    db: &mut dyn Db,
    t: &Table,
    plan: &ImportPlan,
    report: Report,
) -> Result<Imported, String> {
    import_rows(db, t, plan, report, false)
}

/// [`import_table`]; `in_transaction`: the caller has a transaction open (a non-atomic plan
/// then still needs savepoints to skip rows in PostgreSQL).
pub(crate) fn import_rows(
    db: &mut dyn Db,
    t: &Table,
    plan: &ImportPlan,
    report: Report,
    in_transaction: bool,
) -> Result<Imported, String> {
    let d = db.dialect();
    if plan.mapping.is_empty() {
        return Err("no column of the file is mapped to a column of the table".into());
    }
    if matches!(plan.mode, Mode::Upsert | Mode::UpdateOnly) && plan.key.is_empty() {
        return Err("this mode needs the table's key columns".into());
    }
    for k in &plan.key {
        if !plan.mapping.iter().any(|(_, c)| c.eq_ignore_ascii_case(k))
            && matches!(plan.mode, Mode::Upsert | Mode::UpdateOnly)
        {
            return Err(format!("the key column {k} is not mapped"));
        }
    }
    let table = quote_name(d, &plan.table);
    let cols: Vec<String> = plan
        .mapping
        .iter()
        .map(|(_, c)| d.quote_ident(c, false))
        .collect();
    let type_of = |n: usize| plan.target_types.get(n).cloned().unwrap_or_default();
    let kinds: Vec<ColKind> = (0..plan.mapping.len())
        .map(|n| {
            if plan.target_types.get(n).is_some() {
                kind_of_decl(&type_of(n))
            } else {
                ColKind::Text
            }
        })
        .collect();
    let mut out = Imported::default();
    let savepoints = needs_savepoints(d, plan.atomic || in_transaction, plan.on_error);
    // MySQL ends the open transaction at a `CREATE TABLE`: the table is made before it begins,
    // and removed again when the import is rolled back (SQL-11).
    let ddl_first = plan.atomic && !ddl::transactional_ddl(d);
    if ddl_first && let Some(def) = &plan.create {
        for stmt in ddl::create_table(d, def) {
            db.exec(&stmt)?;
        }
    }
    if plan.atomic {
        db.exec(begin_sql(d))?;
    }
    let result = (|| -> Result<(), String> {
        if let Some(def) = &plan.create
            && !ddl_first
        {
            for stmt in ddl::create_table(d, def) {
                db.exec(&stmt)?;
            }
        }
        if plan.mode == Mode::ReplaceAll {
            db.exec(&format!("DELETE FROM {table}"))?;
        }
        let total = t.rows.len() as u64;
        let key_cols: Vec<usize> = plan
            .mapping
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| plan.key.iter().any(|k| k.eq_ignore_ascii_case(c)))
            .map(|(n, _)| n)
            .collect();
        let per_row = matches!(plan.mode, Mode::UpdateOnly)
            || (matches!(plan.mode, Mode::Upsert) && d == Dialect::Generic);
        for (b, chunk) in t.rows.chunks(plan.batch.max(1)).enumerate() {
            let base = b * plan.batch.max(1);
            let rows: Vec<Vec<Cell>> = chunk
                .iter()
                .enumerate()
                .map(|(ci, r)| {
                    plan.mapping
                        .iter()
                        .enumerate()
                        .map(|(n, (i, _))| {
                            value_cell(
                                plan,
                                &type_of(n),
                                r.get(*i).unwrap_or(&None),
                                t.is_quoted(base + ci, *i),
                            )
                        })
                        .collect()
                })
                .collect();
            out.read += rows.len();
            let write_rows = |db: &mut dyn Db, rows: &[Vec<Cell>]| -> Result<usize, String> {
                if per_row {
                    let mut n = 0;
                    for r in rows {
                        n += write_one(
                            db,
                            d,
                            &table,
                            &plan.mapping,
                            &cols,
                            &key_cols,
                            r,
                            &kinds,
                            plan.mode,
                        )?;
                    }
                    return Ok(n);
                }
                let sql = insert_sql(d, &table, &cols, &key_cols, rows, &kinds, plan.mode);
                db.exec(&sql)
            };
            match guarded(db, savepoints, &mut |db| write_rows(db, &rows)) {
                Ok(n) => out.written += n,
                Err(e) => {
                    if plan.on_error == OnError::Stop {
                        // SQL-26: name the row that failed, not the first of the batch.  The
                        // rows go one by one only inside a transaction (the import ends in
                        // ROLLBACK), so nothing of the failed batch stays written.
                        if rows.len() > 1 && (plan.atomic || in_transaction) {
                            for (k, r) in rows.iter().enumerate() {
                                if let Err(e) = guarded(db, savepoints, &mut |db| {
                                    write_rows(db, std::slice::from_ref(r))
                                }) {
                                    return Err(format!("row {}: {e}", base + k + 1));
                                }
                            }
                        }
                        if rows.len() > 1 {
                            return Err(format!("rows {}-{}: {e}", base + 1, base + rows.len()));
                        }
                        return Err(format!("row {}: {e}", base + 1));
                    }
                    // Row by row, to find out which ones the engine refuses.
                    for (k, r) in rows.iter().enumerate() {
                        match guarded(db, savepoints, &mut |db| {
                            write_rows(db, std::slice::from_ref(r))
                        }) {
                            Ok(n) => out.written += n,
                            Err(e) => {
                                out.skipped += 1;
                                if out.errors.len() < 200 {
                                    out.errors.push(format!("row {}: {e}", base + k + 1));
                                }
                            }
                        }
                    }
                }
            }
            if !report(&Progress {
                done: out.read as u64,
                total: Some(total),
                note: format!("{} of {total} rows", out.read),
            }) {
                return Err(CANCELLED.into());
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            if plan.atomic {
                commit(db)?;
            }
            Ok(out)
        }
        Err(mut e) => {
            if plan.atomic {
                let _ = db.exec("ROLLBACK");
                if ddl_first && let Some(def) = &plan.create {
                    match db.exec(&ddl::drop_table(d, &def.qualified())) {
                        Ok(_) => {
                            if e != CANCELLED {
                                e.push_str(" (the new table was removed)")
                            }
                        }
                        Err(_) if e != CANCELLED => e.push_str(&format!(
                            " (the new, partly filled table {} was left behind)",
                            def.qualified()
                        )),
                        Err(_) => {}
                    }
                }
            }
            Err(e)
        }
    }
}

/// `COMMIT`; when it fails the transaction is rolled back rather than left open.
fn commit(db: &mut dyn Db) -> Result<(), String> {
    db.exec("COMMIT").map(drop).inspect_err(|_| {
        let _ = db.exec("ROLLBACK");
    })
}

/// Whether each write needs a savepoint: in PostgreSQL a failed statement aborts the whole
/// transaction, so without one every later row fails too (skipped errors), and the row that
/// failed cannot be located (SQL-26).
fn needs_savepoints(d: Dialect, atomic: bool, _on_error: OnError) -> bool {
    atomic && d == Dialect::Postgres
}

/// `write` behind a savepoint when `savepoint`: on an error only its own work is undone.
fn guarded(
    db: &mut dyn Db,
    savepoint: bool,
    write: &mut dyn FnMut(&mut dyn Db) -> Result<usize, String>,
) -> Result<usize, String> {
    if !savepoint {
        return write(db);
    }
    db.exec("SAVEPOINT forge_import")?;
    match write(db) {
        Ok(n) => {
            db.exec("RELEASE SAVEPOINT forge_import")?;
            Ok(n)
        }
        Err(e) => {
            let _ = db.exec("ROLLBACK TO SAVEPOINT forge_import");
            Err(e)
        }
    }
}

pub(crate) fn insert_sql(
    d: Dialect,
    table: &str,
    cols: &[String],
    key_cols: &[usize],
    rows: &[Vec<Cell>],
    kinds: &[ColKind],
    mode: Mode,
) -> String {
    let values: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "({})",
                r.iter()
                    .zip(kinds)
                    .map(|(c, k)| literal(d, c, *k))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();
    let head = match (mode, d) {
        (Mode::SkipDuplicates, Dialect::Sqlite) => "INSERT OR IGNORE INTO",
        (Mode::SkipDuplicates, Dialect::MySql) => "INSERT IGNORE INTO",
        _ => "INSERT INTO",
    };
    let mut sql = format!(
        "{head} {table} ({}) VALUES {}",
        cols.join(", "),
        values.join(", ")
    );
    match (mode, d) {
        (Mode::SkipDuplicates, Dialect::Postgres | Dialect::DuckDb) => {
            sql.push_str(" ON CONFLICT DO NOTHING")
        }
        (Mode::Upsert, Dialect::Sqlite | Dialect::Postgres | Dialect::DuckDb) => {
            let key: Vec<&String> = key_cols.iter().map(|&n| &cols[n]).collect();
            let sets: Vec<String> = cols
                .iter()
                .enumerate()
                .filter(|(n, _)| !key_cols.contains(n))
                .map(|(_, c)| format!("{c} = excluded.{c}"))
                .collect();
            if sets.is_empty() {
                sql.push_str(&format!(
                    " ON CONFLICT ({}) DO NOTHING",
                    key.iter()
                        .map(|k| k.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            } else {
                sql.push_str(&format!(
                    " ON CONFLICT ({}) DO UPDATE SET {}",
                    key.iter()
                        .map(|k| k.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    sets.join(", ")
                ));
            }
        }
        (Mode::Upsert, Dialect::MySql) => {
            let sets: Vec<String> = cols
                .iter()
                .enumerate()
                .filter(|(n, _)| !key_cols.contains(n))
                .map(|(_, c)| format!("{c} = VALUES({c})"))
                .collect();
            if !sets.is_empty() {
                sql.push_str(&format!(" ON DUPLICATE KEY UPDATE {}", sets.join(", ")));
            }
        }
        _ => {}
    }
    sql
}

#[allow(clippy::too_many_arguments)]
fn write_one(
    db: &mut dyn Db,
    d: Dialect,
    table: &str,
    mapping: &[(usize, String)],
    cols: &[String],
    key_cols: &[usize],
    row: &[Cell],
    kinds: &[ColKind],
    mode: Mode,
) -> Result<usize, String> {
    let _ = mapping;
    let cond = key_cols
        .iter()
        .map(|&n| {
            if row[n].null {
                format!("{} IS NULL", cols[n])
            } else {
                format!("{} = {}", cols[n], literal(d, &row[n], kinds[n]))
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    let sets: Vec<String> = cols
        .iter()
        .enumerate()
        .filter(|(n, _)| !key_cols.contains(n))
        .map(|(n, c)| format!("{c} = {}", literal(d, &row[n], kinds[n])))
        .collect();
    let updated = if sets.is_empty() {
        0
    } else {
        db.exec(&format!(
            "UPDATE {table} SET {} WHERE {cond}",
            sets.join(", ")
        ))?
    };
    if mode == Mode::UpdateOnly || updated > 0 {
        return Ok(updated);
    }
    // Upsert on an engine without the syntax: the row may exist with nothing to change.
    let exists = db.query(&format!("SELECT count(*) FROM {table} WHERE {cond}"))?;
    if exists
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|c| c.text.trim().parse::<i64>().ok())
        .unwrap_or(0)
        > 0
    {
        return Ok(0);
    }
    db.exec(&insert_sql(
        d,
        table,
        cols,
        key_cols,
        std::slice::from_ref(&row.to_vec()),
        kinds,
        Mode::Insert,
    ))
}

/// Runs a SQL script (a dump) statement by statement, in one transaction when `atomic`.
/// The number of statements run.
pub fn run_script(
    db: &mut dyn Db,
    script: &str,
    atomic: bool,
    on_error: OnError,
    report: Report,
) -> Result<Imported, String> {
    let d = db.dialect();
    let statements = crate::sqlrun::split::split_for(script, d);
    let total = statements.len() as u64;
    let mut out = Imported::default();
    // `COPY ... FROM stdin` carries its rows after the statement: only psql can run it.
    if statements.iter().any(|s| {
        crate::sqlrun::run::first_word_for(&s.text, d) == "copy"
            && s.text.to_ascii_lowercase().contains("from stdin")
    }) {
        return Err("this dump loads its rows with COPY ... FROM stdin, which only psql can run: make the dump with pg_dump --inserts (or --column-inserts)".into());
    }
    let savepoints = needs_savepoints(d, atomic, on_error);
    if atomic {
        db.exec(begin_sql(d))?;
    }
    let mut told_tx = false;
    let mut told_meta = false;
    for (n, s) in statements.iter().enumerate() {
        let mut text = s.text.trim();
        // psql's meta commands (`\connect x`) are lines of their own: left out (SQL-13).
        while text.starts_with('\\') {
            text = text
                .split_once('\n')
                .map_or("", |(_, rest)| rest.trim_start());
            if !told_meta {
                told_meta = true;
                out.notes
                    .push("lines of psql meta commands (starting with \\) were ignored".into());
            }
        }
        if text.is_empty() {
            continue;
        }
        // In one transaction the script's own transaction statements would end it (MySQL) or
        // fail (SQLite): they are left out.
        if atomic
            && matches!(
                crate::sqlrun::shape::tx_effect(text, d),
                crate::sqlrun::shape::TxEffect::Begin | crate::sqlrun::shape::TxEffect::End
            )
        {
            if !told_tx {
                told_tx = true;
                out.notes.push(
                    "the script's own BEGIN/COMMIT were ignored: it ran in one transaction".into(),
                );
            }
            out.read += 1;
            continue;
        }
        let run = guarded(db, savepoints, &mut |db| {
            if crate::sqlrun::run::returns_rows_for(text, d) {
                db.query(text).map(|r| r.rows.len())
            } else {
                db.exec(text)
            }
        });
        match run {
            Ok(_) => out.written += 1,
            Err(e) => {
                if on_error == OnError::Stop {
                    if atomic {
                        let _ = db.exec("ROLLBACK");
                    }
                    return Err(format!("statement {} (line {}): {e}", n + 1, s.line + 1));
                }
                out.skipped += 1;
                if out.errors.len() < 200 {
                    out.errors
                        .push(format!("statement {} (line {}): {e}", n + 1, s.line + 1));
                }
            }
        }
        out.read += 1;
        if !report(&Progress {
            done: out.read as u64,
            total: Some(total),
            note: format!("{} of {total} statements", out.read),
        }) {
            if atomic {
                let _ = db.exec("ROLLBACK");
            }
            return Err(CANCELLED.into());
        }
    }
    if atomic {
        commit(db)?;
    }
    Ok(out)
}

/// DuckDB reads Parquet itself: `CREATE TABLE ... AS SELECT *` or `INSERT ... SELECT *`.
pub fn import_parquet(
    db: &mut dyn Db,
    path: &Path,
    table: &str,
    create: bool,
) -> Result<usize, String> {
    if db.dialect() != Dialect::DuckDb {
        return Err("Parquet files are read by DuckDB: import into a DuckDB database, or convert the file to CSV".into());
    }
    let file = path.display().to_string().replace('\'', "''");
    let t = quote_name(db.dialect(), table);
    let sql = if create {
        format!("CREATE TABLE {t} AS SELECT * FROM read_parquet('{file}')")
    } else {
        format!("INSERT INTO {t} SELECT * FROM read_parquet('{file}')")
    };
    db.exec(&sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guess_and_cell_column_parsing_handle_non_ascii_and_oversized_references() {
        assert_eq!(guess_of("aéééééééé — not a date"), Guess::Text);
        assert_eq!(guess_of("2024-05-06 07:08:09"), Guess::DateTime);
        assert_eq!(column_of("C7"), Some(2));
        assert_eq!(column_of("XFD1"), Some(16_383));
        assert_eq!(column_of("ZZZZZZZZZZZZZZZZ1"), None);
    }

    fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut out);
            let o = zip::write::SimpleFileOptions::default();
            for (name, text) in parts {
                z.start_file(*name, o).unwrap();
                z.write_all(text.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        out.into_inner()
    }

    #[test]
    fn sheets_are_found_through_the_workbook_relationships() {
        // SQL-18: the tab order is B (rId2), A (rId1); the parts are named in creation order.
        let sheet = |v: &str| {
            format!(
                "<worksheet><sheetData><row r=\"1\"><c><v>{v}</v></c></row></sheetData></worksheet>"
            )
        };
        let bytes = zip_of(&[
            (
                "xl/workbook.xml",
                "<workbook><sheets><sheet name=\"B\" sheetId=\"2\" r:id=\"rId2\"/><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "<Relationships><Relationship Id=\"rId1\" Type=\"x\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"x\" Target=\"worksheets/sheet2.xml\"/></Relationships>",
            ),
            ("xl/worksheets/sheet1.xml", &sheet("from sheet1")),
            ("xl/worksheets/sheet2.xml", &sheet("from sheet2")),
        ]);
        assert_eq!(xlsx_sheets(&bytes).unwrap(), ["B", "A"]);
        let t = read_xlsx(&bytes, 0, false).unwrap();
        assert_eq!(
            t.rows,
            [[Some("from sheet2".to_string())]],
            "the first tab, B, is sheet2.xml"
        );
        let t = read_xlsx(&bytes, 1, false).unwrap();
        assert_eq!(t.rows, [[Some("from sheet1".to_string())]]);
    }

    #[test]
    fn a_windows_1252_export_reads_back_through_decode() {
        // SQL-28: what the export wrote in Windows-1252 (unencodable characters as `?`) is read
        // back as the same text, not as UTF-8 garbage.
        let (bytes, lossy) = super::super::formats::encode_checked(
            "caf\u{e9};\u{141}\n",
            super::super::formats::Enc::Windows1252,
        );
        assert!(lossy);
        assert_eq!(decode(&bytes), "caf\u{e9};?\n");
    }

    #[test]
    fn blank_lines_of_a_one_column_file_are_rows() {
        // SQL-29
        let t = read_delimited("a\n1\n\n3\n\n", ',', '"', true);
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.rows[1], vec![None]);
        let t = read_delimited("a,b\n1,2\n\n3,4\n", ',', '"', true);
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn an_unclosed_quote_is_reported_with_its_line() {
        // SQL-29
        let e = read_delimited_checked("a,b\n1,2\n3,\"oops\n4,5\n", ',', '"', true).unwrap_err();
        assert!(e.starts_with("line 3:"), "{e}");
        assert!(read_delimited_checked("a,b\n\"x\"\"y\",2\n", ',', '"', true).is_ok());
    }

    #[test]
    fn plus_prefixed_numbers_are_text_and_late_nulls_count() {
        // SQL-27
        assert_eq!(guess_of("+4915112345678"), Guess::Text);
        assert_eq!(guess_of("-12"), Guess::Int);
        let mut rows: Vec<Vec<Option<String>>> =
            (0..20_005).map(|i| vec![Some(i.to_string())]).collect();
        rows.push(vec![None]);
        let t = Table {
            columns: vec!["a".into()],
            rows,
            ..Table::default()
        };
        assert!(
            infer_columns(&t, Dialect::Postgres, &[])
                .iter()
                .all(|c| c.nullable)
        );
    }

    #[test]
    fn quoted_null_tokens_stay_text_on_import() {
        // SQL-17: `NULL` in quotes is the text, `NULL` bare is the token, `,,` is NULL.
        let t = read_delimited("a,b,c\n\"NULL\",NULL,\"\"\n", ',', '"', true);
        assert!(t.is_quoted(0, 0) && !t.is_quoted(0, 1) && t.is_quoted(0, 2));
        let mut p = ImportPlan::new("t", vec![(0, "a".into()), (1, "b".into()), (2, "c".into())]);
        p.null_tokens = vec!["NULL".into()];
        let v = |i: usize| value_cell(&p, "text", &t.rows[0][i], t.is_quoted(0, i));
        assert_eq!(v(0), Cell::text("NULL"));
        assert_eq!(v(1), Cell::null());
        assert_eq!(v(2), Cell::text(""));
    }

    fn one_row_plan(create: bool) -> (Table, ImportPlan) {
        let t = Table {
            columns: vec!["a".into()],
            rows: vec![vec![Some("1".into())], vec![Some("2".into())]],
            ..Table::default()
        };
        let mut p = ImportPlan::new("t", vec![(0, "a".into())]);
        p.batch = 1;
        if create {
            let mut def = TableDef::new("t");
            def.columns = vec![ColumnDef::new("a", "integer")];
            p.create = Some(def);
        }
        (t, p)
    }

    #[test]
    fn on_mysql_the_new_table_is_made_before_the_transaction_and_removed_on_failure() {
        // SQL-11
        use crate::dbdata::testdb::Rec;
        let (t, p) = one_row_plan(true);
        let mut db = Rec::new(Dialect::MySql);
        db.fail_on = Some("INSERT");
        let e = import_table(&mut db, &t, &p, &mut crate::dbdata::no_report()).unwrap_err();
        let pos = |what: &str| {
            db.log
                .iter()
                .position(|l| l.starts_with(what))
                .unwrap_or(usize::MAX)
        };
        assert!(
            pos("CREATE TABLE") < pos("START TRANSACTION"),
            "{:?}",
            db.log
        );
        assert!(pos("ROLLBACK") < pos("DROP TABLE"), "{:?}", db.log);
        assert!(e.contains("the new table was removed"), "{e}");
        // PostgreSQL has transactional DDL: the create is inside the transaction.
        let mut pg = Rec::new(Dialect::Postgres);
        pg.fail_on = Some("INSERT");
        let _ = import_table(&mut pg, &t, &p, &mut crate::dbdata::no_report());
        assert!(
            pg.log[0] == "BEGIN" && pg.log.iter().all(|l| !l.starts_with("DROP TABLE")),
            "{:?}",
            pg.log
        );
    }

    fn sqlite_db(tag: &str) -> (crate::dbdata::RunnerDb, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("forge_sql_import_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = crate::dbdata::RunnerDb::open(
            "sqlite",
            &[(
                "database".to_string(),
                dir.join("t.db").display().to_string(),
            )],
        )
        .expect("the SQLite engine");
        (db, dir)
    }

    #[test]
    fn a_sqlite_dump_with_its_own_transaction_runs_atomically() {
        // SQL-13
        let (mut db, dir) = sqlite_db("dump");
        let dump = "PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\nCREATE TABLE t (a integer);\nINSERT INTO t VALUES (1);\nCOMMIT;\n";
        let r = run_script(
            &mut db,
            dump,
            true,
            OnError::Stop,
            &mut crate::dbdata::no_report(),
        )
        .unwrap();
        assert!(
            r.notes.iter().any(|n| n.contains("own BEGIN/COMMIT")),
            "{:?}",
            r.notes
        );
        assert_eq!(
            db.query("SELECT count(*) FROM t").unwrap().rows[0][0].text,
            "1"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failing_row_is_named_exactly() {
        // SQL-26: row 3 of a 5-row batch violates NOT NULL.
        let (mut db, dir) = sqlite_db("namerow");
        db.exec("CREATE TABLE t (a integer NOT NULL)").unwrap();
        let rows = ["1", "2", "", "4", "5"]
            .iter()
            .map(|v| {
                vec![if v.is_empty() {
                    None
                } else {
                    Some(v.to_string())
                }]
            })
            .collect();
        let t = Table {
            columns: vec!["a".into()],
            rows,
            ..Table::default()
        };
        let p = ImportPlan::new("t", vec![(0, "a".into())]);
        let e = import_table(&mut db, &t, &p, &mut crate::dbdata::no_report()).unwrap_err();
        assert!(e.starts_with("row 3:"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pg_dump_with_copy_is_refused_with_advice() {
        // SQL-13
        use crate::dbdata::testdb::Rec;
        let mut db = Rec::new(Dialect::Postgres);
        let dump = "CREATE TABLE t (a int);\nCOPY t (a) FROM stdin;\n1\n2\n\\.\n";
        let e = run_script(
            &mut db,
            dump,
            true,
            OnError::Stop,
            &mut crate::dbdata::no_report(),
        )
        .unwrap_err();
        assert!(e.contains("pg_dump --inserts"), "{e}");
        assert!(db.log.is_empty(), "nothing ran: {:?}", db.log);
    }
}
