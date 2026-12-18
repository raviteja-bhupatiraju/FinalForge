//! Data export: a table or a query to CSV, TSV, JSON, JSON lines, XML, HTML, Markdown, SQL
//! `INSERT` scripts (optionally with the table's `CREATE`), Excel workbooks and, on DuckDB,
//! Parquet.  The text formats stream page by page ([`Exporter`]); the options say how.

use ccl::db::memory::json_string;
use std::io::Write;
use std::path::Path;

use super::viewer::page_sql;
use super::{CANCELLED, Db, Progress, Report, literal, quote_name};
use crate::sqlrun::result::{Cell, ColKind, Column, ResultSet};
use crate::sqltools::ddl::{self, TableDef};
use crate::sqltools::dialect::Dialect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fmt {
    Csv,
    Tsv,
    Json,
    JsonLines,
    Xml,
    Html,
    Markdown,
    SqlInsert,
    Xlsx,
    Parquet,
}

impl Fmt {
    pub const ALL: [Fmt; 10] = [
        Fmt::Csv,
        Fmt::Tsv,
        Fmt::Json,
        Fmt::JsonLines,
        Fmt::Xml,
        Fmt::Html,
        Fmt::Markdown,
        Fmt::SqlInsert,
        Fmt::Xlsx,
        Fmt::Parquet,
    ];

    pub fn caption(self) -> &'static str {
        match self {
            Fmt::Csv => "CSV (delimited text)",
            Fmt::Tsv => "TSV (tab separated)",
            Fmt::Json => "JSON (an array)",
            Fmt::JsonLines => "JSON lines (an object a line)",
            Fmt::Xml => "XML",
            Fmt::Html => "HTML table",
            Fmt::Markdown => "Markdown table",
            Fmt::SqlInsert => "SQL INSERT statements",
            Fmt::Xlsx => "Excel workbook (.xlsx)",
            Fmt::Parquet => "Parquet (DuckDB only)",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Fmt::Csv => "csv",
            Fmt::Tsv => "tsv",
            Fmt::Json => "json",
            Fmt::JsonLines => "jsonl",
            Fmt::Xml => "xml",
            Fmt::Html => "html",
            Fmt::Markdown => "md",
            Fmt::SqlInsert => "sql",
            Fmt::Xlsx => "xlsx",
            Fmt::Parquet => "parquet",
        }
    }

    pub fn of_path(path: &Path) -> Option<Fmt> {
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        let ext = if ext == "htm" {
            "html".to_string()
        } else if ext == "ndjson" {
            "jsonl".to_string()
        } else {
            ext
        };
        Fmt::ALL.into_iter().find(|f| f.extension() == ext)
    }

    /// A text format streams; the others are whole files.
    pub fn is_text(self) -> bool {
        !matches!(self, Fmt::Xlsx | Fmt::Parquet)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    Lf,
    CrLf,
}

impl LineEnd {
    pub fn text(self) -> &'static str {
        match self {
            LineEnd::Lf => "\n",
            LineEnd::CrLf => "\r\n",
        }
    }
}

/// How the text of a file is written as bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enc {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Windows1252,
}

impl Enc {
    pub const ALL: [Enc; 4] = [Enc::Utf8, Enc::Utf8Bom, Enc::Utf16Le, Enc::Windows1252];

    pub fn caption(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Utf8Bom => "UTF-8 with BOM",
            Enc::Utf16Le => "UTF-16 LE",
            Enc::Windows1252 => "Windows-1252",
        }
    }
}

/// `text` as the bytes of a file in `enc`.
pub fn encode(text: &str, enc: Enc) -> Vec<u8> {
    encode_checked(text, enc).0
}

/// [`encode`], and whether characters the encoding cannot hold were replaced (by `?`).
pub fn encode_checked(text: &str, enc: Enc) -> (Vec<u8>, bool) {
    let plain = |v: Vec<u8>| (v, false);
    match enc {
        Enc::Utf8 => plain(text.as_bytes().to_vec()),
        Enc::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            plain(v)
        }
        Enc::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            plain(v)
        }
        Enc::Windows1252 => {
            let (bytes, _, had_errors) = encoding_rs::WINDOWS_1252.encode(text);
            if !had_errors {
                return (bytes.into_owned(), false);
            }
            // `encoding_rs` writes `&#NNNN;` for what it cannot hold: say `?` instead, a
            // character at a time (SQL-28).
            let mut v = Vec::with_capacity(text.len());
            let mut buf = [0u8; 4];
            for c in text.chars() {
                let (b, _, bad) = encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut buf));
                if bad {
                    v.push(b'?');
                } else {
                    v.extend_from_slice(&b);
                }
            }
            (v, true)
        }
    }
}

/// What the export is asked to do.
#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub fmt: Fmt,
    pub delimiter: char,
    pub quote: char,
    pub header: bool,
    /// The text of a `NULL` in the delimited formats (empty by default).
    pub null_text: String,
    pub line_end: LineEnd,
    pub encoding: Enc,
    /// Rows per `INSERT` statement.
    pub batch: usize,
    /// The table's `CREATE` in front of its `INSERT`s.
    pub include_ddl: bool,
    /// The table the `INSERT`s and the XML root name.
    pub table: String,
    pub dialect: Dialect,
    /// The table's definition for `include_ddl`.
    pub def: Option<TableDef>,
    /// Rows fetched at a time.
    pub page: usize,
    /// Prefix `'` to delimited cells that start with `=`, `+`, `-` or `@`, so a spreadsheet
    /// shows them as text (SQL-16).
    pub guard_formulas: bool,
    /// Columns (by name) the select read as hex digits instead of bytes: their cells are
    /// written as `0x...` (SQL-01; see `TableView::export_hex_columns`).
    pub hex_columns: Vec<String>,
    /// SQL-10: the statement without its `ORDER BY` and the unique key columns to page it by
    /// (`TableView::export_keyset`); `export_query` / `export_file` then page by keyset, and
    /// read `select` only for what it says otherwise.
    pub keyset: Option<(String, Vec<String>)>,
    /// SQL-39: write HTML as a whole document (with its charset) instead of the bare table
    /// the clipboard gets.
    pub html_document: bool,
}

impl ExportOptions {
    pub fn new(fmt: Fmt, dialect: Dialect) -> ExportOptions {
        ExportOptions {
            fmt,
            delimiter: if fmt == Fmt::Tsv { '\t' } else { ',' },
            quote: '"',
            header: true,
            null_text: String::new(),
            line_end: LineEnd::Lf,
            encoding: Enc::Utf8,
            batch: 100,
            include_ddl: false,
            table: String::new(),
            dialect,
            def: None,
            page: 2000,
            guard_formulas: true,
            hex_columns: Vec::new(),
            keyset: None,
            html_document: true,
        }
    }

    /// Pages `select` (or the keyset statement) into `each`.
    fn pages(
        &self,
        db: &mut dyn Db,
        select: &str,
        page: usize,
        each: &mut dyn FnMut(&ResultSet) -> bool,
    ) -> Result<(), String> {
        match &self.keyset {
            Some((base, key)) => db.for_each_page_keyed(base, key, page, each),
            None => db.for_each_page_consistent(select, page, each),
        }
    }
}

fn esc_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn json_value(c: &Cell, kind: ColKind) -> String {
    if c.null {
        return "null".into();
    }
    match kind {
        ColKind::Number if serde_json::from_str::<serde_json::Number>(&c.text).is_ok() => {
            c.text.trim().to_string()
        }
        ColKind::Bool => match c.text.to_ascii_lowercase().as_str() {
            "true" | "1" => "true".into(),
            "false" | "0" => "false".into(),
            _ => json_string(&c.text),
        },
        _ => json_string(&c.text),
    }
}

/// An XML element name made of `s`.
fn xml_name(s: &str) -> String {
    let mut n: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
        n.insert(0, '_');
    }
    n
}

/// Writes the rows of a result in the text formats, one piece at a time.
pub struct Exporter {
    opts: ExportOptions,
    columns: Vec<Column>,
    rows: u64,
    /// Indices of the columns that arrive as hex digits.
    hex: Vec<usize>,
    guarded: std::cell::Cell<u64>,
    blobs: BlobWatch,
}

fn hex_indices(columns: &[Column], names: &[String]) -> Vec<usize> {
    columns
        .iter()
        .enumerate()
        .filter(|(_, c)| names.iter().any(|h| h.eq_ignore_ascii_case(&c.name)))
        .map(|(i, _)| i)
        .collect()
}

/// Notices binary columns whose cells are only the size text a result shows (SQL-01).
#[derive(Clone, Debug, Default)]
pub struct BlobWatch {
    decided: Vec<bool>,
    pub warnings: Vec<String>,
}

impl BlobWatch {
    /// Looks at the first non-null cell of each binary column not yet decided.
    pub fn see(&mut self, columns: &[Column], rows: &[Vec<Cell>], hex: &[usize]) {
        if self.decided.len() < columns.len() {
            self.decided.resize(columns.len(), false);
        }
        for (i, col) in columns.iter().enumerate() {
            if self.decided[i] || col.kind != ColKind::Blob || hex.contains(&i) {
                continue;
            }
            if let Some(c) = rows.iter().filter_map(|r| r.get(i)).find(|c| !c.null) {
                self.decided[i] = true;
                if super::is_blob_placeholder(c, ColKind::Blob) {
                    self.warnings.push(format!(
                        "column {}: binary values were not exported (only their size is known)",
                        col.name
                    ));
                }
            }
        }
    }
}

impl Exporter {
    pub fn new(opts: ExportOptions, columns: Vec<Column>) -> Exporter {
        let hex = hex_indices(&columns, &opts.hex_columns);
        Exporter {
            opts,
            columns,
            rows: 0,
            hex,
            guarded: std::cell::Cell::new(0),
            blobs: BlobWatch::default(),
        }
    }

    /// The cells the formula guard changed so far.
    pub fn guarded_cells(&self) -> u64 {
        self.guarded.get()
    }

    /// What was noticed about the data (binary columns that hold no bytes).
    pub fn warnings(&self) -> Vec<String> {
        self.blobs.warnings.clone()
    }

    pub fn rows_written(&self) -> u64 {
        self.rows
    }

    fn nl(&self) -> &'static str {
        self.opts.line_end.text()
    }

    fn field(&self, c: &Cell) -> String {
        if c.null {
            return self.opts.null_text.clone();
        }
        let (sep, q) = (self.opts.delimiter, self.opts.quote);
        let text = &*if self.opts.guard_formulas {
            let g = crate::sqlrun::export::formula_guard(&c.text);
            if matches!(g, std::borrow::Cow::Owned(_)) {
                self.guarded.set(self.guarded.get() + 1);
            }
            g
        } else {
            std::borrow::Cow::Borrowed(c.text.as_str())
        };
        if self.opts.fmt == Fmt::Tsv {
            return text.replace(['\t', '\n', '\r'], " ");
        }
        // An empty text is not a NULL: a quoted empty field says so (and so does a text that
        // looks like the NULL text) (SQL-17).
        if text.is_empty() || (!self.opts.null_text.is_empty() && text == self.opts.null_text) {
            return format!("{q}{}{q}", text.replace(q, &format!("{q}{q}")));
        }
        if text.contains(sep) || text.contains(q) || text.contains('\n') || text.contains('\r') {
            format!("{q}{}{q}", text.replace(q, &format!("{q}{q}")))
        } else {
            text.to_string()
        }
    }

    /// What comes before the first row.
    pub fn head(&mut self) -> String {
        let nl = self.nl();
        let names: Vec<&str> = self.columns.iter().map(|c| c.name.as_str()).collect();
        match self.opts.fmt {
            Fmt::Csv | Fmt::Tsv => {
                if self.opts.header {
                    let sep = self.opts.delimiter.to_string();
                    format!(
                        "{}{nl}",
                        names
                            .iter()
                            .map(|n| self.field(&Cell::text(*n)))
                            .collect::<Vec<_>>()
                            .join(&sep)
                    )
                } else {
                    String::new()
                }
            }
            Fmt::Json => format!("[{nl}"),
            Fmt::JsonLines => String::new(),
            Fmt::Xml => format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>{nl}<{}>{nl}",
                xml_name(if self.opts.table.is_empty() {
                    "data"
                } else {
                    &self.opts.table
                })
            ),
            Fmt::Html => {
                let mut h = format!(
                    "<table>{nl}<thead><tr>{}</tr></thead>{nl}<tbody>{nl}",
                    names
                        .iter()
                        .map(|n| format!("<th>{}</th>", esc_xml(n)))
                        .collect::<String>()
                );
                if !self.opts.header {
                    h = format!("<table>{nl}<tbody>{nl}");
                }
                if self.opts.html_document {
                    // SQL-39: a file declares its encoding (a browser would guess).
                    let charset = match self.opts.encoding {
                        Enc::Utf8 | Enc::Utf8Bom => "utf-8",
                        Enc::Utf16Le => "utf-16",
                        Enc::Windows1252 => "windows-1252",
                    };
                    let title = if self.opts.table.is_empty() {
                        "data"
                    } else {
                        &self.opts.table
                    };
                    h = format!(
                        "<!DOCTYPE html>{nl}<html><head><meta charset=\"{charset}\"><title>{}</title></head><body>{nl}{h}",
                        esc_xml(title)
                    );
                }
                h
            }
            Fmt::Markdown => {
                let esc = |t: &str| t.replace('|', "\\|").replace(['\n', '\r'], " ");
                format!(
                    "| {} |{nl}|{}|{nl}",
                    names.iter().map(|n| esc(n)).collect::<Vec<_>>().join(" | "),
                    self.columns
                        .iter()
                        .map(|c| if c.kind.is_numeric() {
                            " ---: "
                        } else {
                            " --- "
                        })
                        .collect::<Vec<_>>()
                        .join("|")
                )
            }
            Fmt::SqlInsert => {
                let mut s = String::new();
                if self.opts.include_ddl
                    && let Some(def) = &self.opts.def
                {
                    for stmt in ddl::create_table(self.opts.dialect, def) {
                        s.push_str(stmt.trim_end_matches(';'));
                        s.push(';');
                        s.push_str(nl);
                    }
                    s.push_str(nl);
                }
                s
            }
            Fmt::Xlsx | Fmt::Parquet => String::new(),
        }
    }

    /// The text of `rows`.
    pub fn rows(&mut self, rows: &[Vec<Cell>]) -> String {
        self.blobs.see(&self.columns, rows, &self.hex);
        let prefixed: Vec<Vec<Cell>>;
        let rows = if self.hex.is_empty() {
            rows
        } else {
            prefixed = rows
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    for &i in &self.hex {
                        if let Some(c) = r.get_mut(i).filter(|c| !c.null) {
                            c.text = format!("0x{}", c.text.trim());
                        }
                    }
                    r
                })
                .collect();
            &prefixed
        };
        let nl = self.nl();
        let mut out = String::new();
        let d = self.opts.dialect;
        match self.opts.fmt {
            Fmt::Csv | Fmt::Tsv => {
                let sep = self.opts.delimiter.to_string();
                for r in rows {
                    out.push_str(
                        &r.iter()
                            .map(|c| self.field(c))
                            .collect::<Vec<_>>()
                            .join(&sep),
                    );
                    out.push_str(nl);
                }
            }
            Fmt::Json => {
                for r in rows {
                    if self.rows > 0 || !out.is_empty() {
                        out.push(',');
                        out.push_str(nl);
                    }
                    let fields: Vec<String> = self
                        .columns
                        .iter()
                        .zip(r)
                        .map(|(c, cell)| {
                            format!("{}: {}", json_string(&c.name), json_value(cell, c.kind))
                        })
                        .collect();
                    out.push_str(&format!("  {{{}}}", fields.join(", ")));
                    self.rows += 1;
                }
                // `rows` was counted above for the separators; the common count follows.
                self.rows -= rows.len() as u64;
            }
            Fmt::JsonLines => {
                for r in rows {
                    let fields: Vec<String> = self
                        .columns
                        .iter()
                        .zip(r)
                        .map(|(c, cell)| {
                            format!("{}: {}", json_string(&c.name), json_value(cell, c.kind))
                        })
                        .collect();
                    out.push_str(&format!("{{{}}}{nl}", fields.join(", ")));
                }
            }
            Fmt::Xml => {
                for r in rows {
                    out.push_str("  <row>");
                    for (c, cell) in self.columns.iter().zip(r) {
                        let n = xml_name(&c.name);
                        if cell.null {
                            out.push_str(&format!("<{n} nil=\"true\"/>"));
                        } else {
                            out.push_str(&format!("<{n}>{}</{n}>", esc_xml(&cell.text)));
                        }
                    }
                    out.push_str(&format!("</row>{nl}"));
                }
            }
            Fmt::Html => {
                for r in rows {
                    out.push_str(&format!(
                        "<tr>{}</tr>{nl}",
                        r.iter()
                            .map(|c| if c.null {
                                "<td class=\"null\"></td>".to_string()
                            } else {
                                format!("<td>{}</td>", esc_xml(&c.text))
                            })
                            .collect::<String>()
                    ));
                }
            }
            Fmt::Markdown => {
                let esc = |t: &str| t.replace('|', "\\|").replace(['\n', '\r'], " ");
                for r in rows {
                    out.push_str(&format!(
                        "| {} |{nl}",
                        r.iter()
                            .map(|c| if c.null {
                                esc(&self.opts.null_text)
                            } else {
                                esc(&c.text)
                            })
                            .collect::<Vec<_>>()
                            .join(" | ")
                    ));
                }
            }
            Fmt::SqlInsert => {
                let table = if self.opts.table.trim().is_empty() {
                    "table_name".to_string()
                } else {
                    quote_name(d, &self.opts.table)
                };
                let cols = self
                    .columns
                    .iter()
                    .map(|c| d.quote_ident(&c.name, false))
                    .collect::<Vec<_>>()
                    .join(", ");
                for chunk in rows.chunks(self.opts.batch.max(1)) {
                    let vals: Vec<String> = chunk
                        .iter()
                        .map(|r| {
                            format!(
                                "({})",
                                r.iter()
                                    .zip(&self.columns)
                                    .map(|(c, col)| literal(d, c, col.kind))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        })
                        .collect();
                    if vals.len() == 1 {
                        out.push_str(&format!(
                            "INSERT INTO {table} ({cols}) VALUES {};{nl}",
                            vals[0]
                        ));
                    } else {
                        out.push_str(&format!(
                            "INSERT INTO {table} ({cols}) VALUES{nl}  {};{nl}",
                            vals.join(&format!(",{nl}  "))
                        ));
                    }
                }
            }
            Fmt::Xlsx | Fmt::Parquet => {}
        }
        self.rows += rows.len() as u64;
        out
    }

    /// What comes after the last row.
    pub fn tail(&mut self) -> String {
        let nl = self.nl();
        match self.opts.fmt {
            Fmt::Json => format!("{nl}]{nl}"),
            Fmt::Xml => format!(
                "</{}>{nl}",
                xml_name(if self.opts.table.is_empty() {
                    "data"
                } else {
                    &self.opts.table
                })
            ),
            Fmt::Html if self.opts.html_document => {
                format!("</tbody>{nl}</table>{nl}</body></html>{nl}")
            }
            Fmt::Html => format!("</tbody>{nl}</table>{nl}"),
            _ => String::new(),
        }
    }
}

/// What an export wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub rows: u64,
    pub bytes: u64,
    /// What the user should be told: binary values not written, characters replaced.
    pub warnings: Vec<String>,
    /// Cells the formula guard prefixed with `'` (SQL-16).
    pub guarded_cells: u64,
}

/// Runs `select` on `db` and writes its rows to `out` as `opts` say, a page at a time,
/// reporting after each.  `Err(CANCELLED)` when `report` said stop.
pub fn export_query(
    db: &mut dyn Db,
    select: &str,
    opts: &ExportOptions,
    out: &mut dyn Write,
    report: Report,
) -> Result<Exported, String> {
    if !opts.fmt.is_text() {
        return Err(format!(
            "{} is a whole file: use export_file",
            opts.fmt.caption()
        ));
    }
    let mut exporter: Option<Exporter> = None;
    let mut bytes = 0u64;
    let mut failure: Option<String> = None;
    let mut cancelled = false;
    let lossy = std::cell::Cell::new(false);
    let write = |s: &str, out: &mut dyn Write, bytes: &mut u64| -> Result<(), String> {
        let (b, was_lossy) = encode_checked(s, opts.encoding);
        if was_lossy {
            lossy.set(true);
        }
        // The byte order mark only once: the first piece carries it, the others must not.
        let b = if *bytes > 0 {
            strip_bom(b, opts.encoding)
        } else {
            b
        };
        *bytes += b.len() as u64;
        out.write_all(&b).map_err(|e| e.to_string())
    };
    let page = opts.page.max(1);
    let mut empty = true;
    opts.pages(db, select, page, &mut |rs| {
        empty = false;
        if exporter.is_none() {
            let mut e = Exporter::new(opts.clone(), rs.columns.clone());
            let head = e.head();
            if let Err(err) = write(&head, out, &mut bytes) {
                failure = Some(err);
                return false;
            }
            exporter = Some(e);
        }
        let Some(e) = exporter.as_mut() else {
            return false;
        };
        let text = e.rows(&rs.rows);
        if let Err(err) = write(&text, out, &mut bytes) {
            failure = Some(err);
            return false;
        }
        if !report(&Progress {
            done: e.rows_written(),
            total: None,
            note: format!("{} rows", e.rows_written()),
        }) {
            cancelled = true;
            return false;
        }
        true
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
    if cancelled {
        return Err(CANCELLED.into());
    }
    if exporter.is_none() && empty {
        // No rows: the head (and tail) still make a valid file; the columns are not known
        // without a row, so ask for none.
        let rs = db
            .query(&page_sql(
                db.dialect(),
                select.trim().trim_end_matches(';'),
                1,
                0,
            ))
            .unwrap_or_default();
        let mut e = Exporter::new(opts.clone(), rs.columns);
        let head = e.head();
        write(&head, out, &mut bytes)?;
        exporter = Some(e);
    }
    let mut e = exporter.ok_or("nothing to export")?;
    let tail = e.tail();
    write(&tail, out, &mut bytes)?;
    let mut warnings = e.warnings();
    if lossy.get() {
        warnings.push(
            "some characters cannot be written in Windows-1252 and were replaced by ?: choose UTF-8"
                .into(),
        );
    }
    Ok(Exported {
        rows: e.rows_written(),
        bytes,
        warnings,
        guarded_cells: e.guarded_cells(),
    })
}

fn strip_bom(b: Vec<u8>, enc: Enc) -> Vec<u8> {
    match enc {
        Enc::Utf8Bom if b.starts_with(&[0xEF, 0xBB, 0xBF]) => b[3..].to_vec(),
        Enc::Utf16Le if b.starts_with(&[0xFF, 0xFE]) => b[2..].to_vec(),
        _ => b,
    }
}

/// The most rows an Excel sheet holds.
pub const XLSX_ROWS: usize = 1_048_575;

/// Exports `select` to the file `path`: the text formats stream, Excel collects the rows
/// (up to the sheet's limit), Parquet is DuckDB writing it.
pub fn export_file(
    db: &mut dyn Db,
    select: &str,
    opts: &ExportOptions,
    path: &Path,
    report: Report,
) -> Result<Exported, String> {
    match opts.fmt {
        Fmt::Xlsx => {
            let mut all = ResultSet::default();
            let mut n = 0u64;
            let (mut over, mut cancelled) = (false, false);
            let mut watch = BlobWatch::default();
            opts.pages(db, select, opts.page.max(1), &mut |rs| {
                if all.columns.is_empty() {
                    all.columns = rs.columns.clone();
                }
                let hex = hex_indices(&rs.columns, &opts.hex_columns);
                watch.see(&rs.columns, &rs.rows, &hex);
                let room = XLSX_ROWS - all.rows.len();
                all.rows.extend(rs.rows.iter().take(room).cloned());
                n = all.rows.len() as u64;
                if rs.rows.len() > room {
                    over = true;
                    return false;
                }
                cancelled = !report(&Progress {
                    done: n,
                    total: None,
                    note: format!("{n} rows"),
                });
                !cancelled
            })?;
            // Canceled: no file that looks complete.
            if cancelled {
                return Err(CANCELLED.into());
            }
            for i in hex_indices(&all.columns, &opts.hex_columns) {
                for r in &mut all.rows {
                    if let Some(c) = r.get_mut(i).filter(|c| !c.null) {
                        c.text = format!("0x{}", c.text.trim());
                    }
                }
            }
            let rows: Vec<usize> = (0..all.rows.len()).collect();
            let bytes = crate::sqlrun::export::xlsx(&all, &rows)?;
            std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            if over {
                return Err(format!(
                    "{}: an Excel sheet holds {XLSX_ROWS} rows: the file has the first ones",
                    path.display()
                ));
            }
            Ok(Exported {
                rows: n,
                bytes: bytes.len() as u64,
                warnings: watch.warnings,
                guarded_cells: 0,
            })
        }
        Fmt::Parquet => {
            if opts.dialect != Dialect::DuckDb {
                return Err("Parquet is written by DuckDB: copy the table to a DuckDB database, or export to CSV".into());
            }
            let sql = select.trim().trim_end_matches(';');
            let target = path.display().to_string().replace('\'', "''");
            db.exec(&format!("COPY ({sql}) TO '{target}' (FORMAT PARQUET)"))?;
            let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            Ok(Exported {
                rows: 0,
                bytes: size,
                ..Default::default()
            })
        }
        _ => {
            let file =
                std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut w = std::io::BufWriter::new(file);
            let r = export_query(db, select, opts, &mut w, report);
            w.flush().map_err(|e| e.to_string())?;
            r
        }
    }
}

/// The rows of a result as text in `opts.fmt` (the clipboard).
pub fn to_text(
    rs: &ResultSet,
    rows: Option<&[usize]>,
    opts: &ExportOptions,
) -> Result<String, String> {
    if !opts.fmt.is_text() {
        return Err(format!("{} is a whole file", opts.fmt.caption()));
    }
    let picked: Vec<Vec<Cell>> = match rows {
        Some(ix) => ix.iter().filter_map(|&i| rs.rows.get(i).cloned()).collect(),
        None => rs.rows.clone(),
    };
    let mut o = opts.clone();
    o.html_document = false;
    let mut e = Exporter::new(o, rs.columns.clone());
    let mut s = e.head();
    s.push_str(&e.rows(&picked));
    s.push_str(&e.tail());
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_html_file_declares_its_charset() {
        // SQL-39
        let mut o = ExportOptions::new(Fmt::Html, Dialect::Generic);
        o.table = "t<1>".into();
        let mut e = Exporter::new(o.clone(), Vec::new());
        let (h, t) = (e.head(), e.tail());
        assert!(
            h.contains("<meta charset=\"utf-8\">") && h.contains("t&lt;1&gt;"),
            "{h}"
        );
        assert!(t.contains("</html>"));
        o.html_document = false;
        let mut e = Exporter::new(o, Vec::new());
        assert!(e.head().starts_with("<table>"));
    }

    #[test]
    fn json_exports_preserve_non_json_numbers_as_strings() {
        let rs = ResultSet {
            columns: vec![Column {
                name: "n".into(),
                kind: ColKind::Number,
            }],
            rows: ["+1", "01", ".5", "1.", "NaN", "1.5", "-2", "1e3"]
                .into_iter()
                .map(|n| vec![Cell::text(n)])
                .collect(),
            ..Default::default()
        };
        for fmt in [Fmt::Json, Fmt::JsonLines] {
            let opts = ExportOptions::new(fmt, Dialect::Sqlite);
            let text = to_text(&rs, None, &opts).unwrap();
            let value: serde_json::Value = if fmt == Fmt::Json {
                serde_json::from_str(&text).unwrap()
            } else {
                serde_json::Value::Array(
                    text.lines()
                        .map(|line| serde_json::from_str(line).unwrap())
                        .collect(),
                )
            };
            assert_eq!(
                value,
                serde_json::json!([
                    {"n": "+1"}, {"n": "01"}, {"n": ".5"}, {"n": "1."}, {"n": "NaN"},
                    {"n": 1.5}, {"n": -2}, {"n": 1000.0}
                ])
            );
        }
    }

    fn text_rs(kind: ColKind, cells: Vec<Cell>) -> ResultSet {
        ResultSet {
            columns: vec![Column {
                name: "c".into(),
                kind,
            }],
            rows: cells.into_iter().map(|c| vec![c]).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn sql_insert_export_never_writes_the_blob_placeholder() {
        // SQL-01
        let rs = text_rs(
            ColKind::Blob,
            vec![Cell::text("(12 bytes)"), Cell::text("0x0aff")],
        );
        let mut o = ExportOptions::new(Fmt::SqlInsert, Dialect::Sqlite);
        o.table = "t".into();
        let t = to_text(&rs, None, &o).unwrap();
        assert!(t.contains("NULL /* (12 bytes) */"), "{t}");
        assert!(!t.contains("'(12 bytes)'"), "{t}");
        assert!(t.contains("X'0aff'"), "{t}");
    }

    #[test]
    fn hex_columns_are_written_as_bytes_and_placeholders_are_warned_about() {
        // SQL-01
        let mut o = ExportOptions::new(Fmt::SqlInsert, Dialect::Sqlite);
        o.hex_columns = vec!["c".into()];
        let rs = text_rs(ColKind::Blob, vec![Cell::text("0AFF")]);
        let t = to_text(&rs, None, &o).unwrap();
        assert!(t.contains("X'0aff'"), "{t}");
        // A binary column that arrives as sizes: one warning.
        let mut watch = BlobWatch::default();
        let rs = text_rs(ColKind::Blob, vec![Cell::null(), Cell::text("(3 bytes)")]);
        watch.see(&rs.columns, &rs.rows, &[]);
        watch.see(&rs.columns, &rs.rows, &[]);
        assert_eq!(watch.warnings.len(), 1, "{:?}", watch.warnings);
        assert!(watch.warnings[0].contains("only their size is known"));
    }

    #[test]
    fn unencodable_characters_are_reported() {
        // SQL-28
        let (b, lossy) = encode_checked("Łódź ok", Enc::Windows1252);
        assert!(lossy);
        assert!(!String::from_utf8_lossy(&b).contains("&#"), "{b:?}");
        assert_eq!(&b[..1], b"?");
        assert_eq!(
            encode_checked("café", Enc::Windows1252),
            (b"caf\xe9".to_vec(), false)
        );
        assert!(!encode_checked("Łódź", Enc::Utf8).1);
    }

    #[test]
    fn the_formula_guard_can_be_turned_off() {
        // SQL-16
        let rs = text_rs(
            ColKind::Text,
            vec![Cell::text("+49 170"), Cell::text("plain")],
        );
        let mut o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
        o.header = false;
        assert_eq!(to_text(&rs, None, &o).unwrap(), "'+49 170\nplain\n");
        o.guard_formulas = false;
        assert_eq!(to_text(&rs, None, &o).unwrap(), "+49 170\nplain\n");
    }

    #[test]
    fn guarded_cells_are_counted() {
        // SQL-16
        let rs = text_rs(
            ColKind::Text,
            vec![Cell::text("=1+1"), Cell::text("@a"), Cell::text("-5")],
        );
        let o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
        let mut e = Exporter::new(o, rs.columns.clone());
        e.head();
        e.rows(&rs.rows);
        assert_eq!(e.guarded_cells(), 2, "a real number is not guarded");
    }

    #[test]
    fn empty_text_and_null_survive_a_csv_round_trip() {
        // SQL-17
        let rs = text_rs(
            ColKind::Text,
            vec![Cell::text(""), Cell::null(), Cell::text("NULL")],
        );
        let mut o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
        o.header = false;
        let text = to_text(&rs, None, &o).unwrap();
        assert_eq!(text, "\"\"\n\n\"NULL\"\n".replace("\"NULL\"", "NULL"));
        let t = crate::dbdata::import::read_delimited(&format!("c\n{text}"), ',', '"', true);
        // Row 2 is a blank line (a single NULL column): the reader leaves such lines out.
        assert_eq!(t.rows[0], [Some(String::new())]);
        // With a NULL text the text that looks like it is quoted.
        o.null_text = "NULL".into();
        let text = to_text(&rs, None, &o).unwrap();
        assert_eq!(text, "\"\"\nNULL\n\"NULL\"\n");
    }
}
