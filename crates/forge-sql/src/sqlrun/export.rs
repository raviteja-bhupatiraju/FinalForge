//! A result as text for the clipboard and for files: CSV, TSV, JSON,
//! Markdown, SQL `INSERT`s, and an Excel workbook (`.xlsx`, written with
//! the `zip` crate the IDE already has; inline strings, no shared strings
//! table, no styles).

use ccl::db::memory::json_string;
use std::io::Write;
use std::path::Path;

use super::result::{Cell, ColKind, ResultSet};
use crate::sqltools::dialect::Dialect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Tsv,
    Json,
    Markdown,
    SqlInsert,
    Xlsx,
}

impl Format {
    pub const ALL: [Format; 6] = [
        Format::Csv,
        Format::Tsv,
        Format::Json,
        Format::Markdown,
        Format::SqlInsert,
        Format::Xlsx,
    ];

    pub fn caption(self) -> &'static str {
        match self {
            Format::Csv => "CSV",
            Format::Tsv => "Tab separated",
            Format::Json => "JSON",
            Format::Markdown => "Markdown table",
            Format::SqlInsert => "SQL INSERT statements",
            Format::Xlsx => "Excel workbook",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Json => "json",
            Format::Markdown => "md",
            Format::SqlInsert => "sql",
            Format::Xlsx => "xlsx",
        }
    }

    /// The format a file name asks for.
    pub fn of_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Format::ALL.into_iter().find(|f| f.extension() == ext)
    }
}

/// `rows` (indices into the result; all when `None`) as `format`, text
/// formats only.  `d`: the dialect the `INSERT`s are written in.
pub fn to_text(
    r: &ResultSet,
    rows: Option<&[usize]>,
    format: Format,
    table: &str,
    d: Dialect,
) -> Result<String, String> {
    to_text_with(r, rows, format, table, d, true)
}

/// [`to_text`] where `guard_formulas` says whether delimited cells that start with `=`, `+`, `-`
/// or `@` get a `'` in front.  Text pasted into another program is not an opened spreadsheet
/// file: a copy should pass `false` (SQL-16).
pub fn to_text_with(
    r: &ResultSet,
    rows: Option<&[usize]>,
    format: Format,
    table: &str,
    d: Dialect,
    guard_formulas: bool,
) -> Result<String, String> {
    let all: Vec<usize>;
    let rows = match rows {
        Some(r) => r,
        None => {
            all = (0..r.rows.len()).collect();
            &all
        }
    };
    Ok(match format {
        Format::Csv => delimited(r, rows, ',', true, guard_formulas),
        Format::Tsv => delimited(r, rows, '\t', false, guard_formulas),
        Format::Json => json(r, rows),
        Format::Markdown => markdown(r, rows),
        Format::SqlInsert => sql_inserts(r, rows, table, d),
        Format::Xlsx => return Err("an Excel workbook is a file: use export to a file".into()),
    })
}

/// Writes `rows` of `r` to `path` in the format its extension names
/// (`format` overrides; `d` as in [`to_text`]).
pub fn to_file(
    r: &ResultSet,
    rows: Option<&[usize]>,
    path: &Path,
    format: Option<Format>,
    table: &str,
    d: Dialect,
) -> Result<Format, String> {
    to_file_with(r, rows, path, format, table, d, true)
}

/// [`to_file`] with the formula guard as in [`to_text_with`].
pub fn to_file_with(
    r: &ResultSet,
    rows: Option<&[usize]>,
    path: &Path,
    format: Option<Format>,
    table: &str,
    d: Dialect,
    guard_formulas: bool,
) -> Result<Format, String> {
    let format = format
        .or_else(|| Format::of_path(path))
        .unwrap_or(Format::Csv);
    if format == Format::Xlsx {
        let all: Vec<usize>;
        let rows = match rows {
            Some(r) => r,
            None => {
                all = (0..r.rows.len()).collect();
                &all
            }
        };
        std::fs::write(path, xlsx(r, rows)?).map_err(|e| format!("{}: {e}", path.display()))?;
    } else {
        std::fs::write(
            path,
            to_text_with(r, rows, format, table, d, guard_formulas)?,
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(format)
}

/// Spreadsheet formula-injection guard for delimited exports: text that starts with `=`, `+`, `-`,
/// `@`, a tab or a carriage return gets a leading `'`, so a spreadsheet shows it as text instead of
/// running it.  Real numbers (`-5`, `+1.5`) stay as they are.
pub fn formula_guard(text: &str) -> std::borrow::Cow<'_, str> {
    let risky = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    if risky && !text.trim().parse::<f64>().is_ok_and(f64::is_finite) {
        std::borrow::Cow::Owned(format!("'{text}"))
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

fn csv_field(text: &str, sep: char, guard: bool, null: bool) -> String {
    let guarded;
    let text = if guard {
        guarded = formula_guard(text);
        &*guarded
    } else {
        text
    };
    // An empty text is not a NULL: it is written `""` (SQL-17).
    if text.is_empty() && !null {
        return "\"\"".into();
    }
    if text.contains(sep) || text.contains('"') || text.contains('\n') || text.contains('\r') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

fn delimited(r: &ResultSet, rows: &[usize], sep: char, quote: bool, guard: bool) -> String {
    let field = |t: &str, null: bool| {
        if quote {
            csv_field(t, sep, guard, null)
        } else if guard {
            formula_guard(t).replace(['\t', '\n', '\r'], " ")
        } else {
            t.replace(['\t', '\n', '\r'], " ")
        }
    };
    let mut out = String::new();
    out.push_str(
        &r.columns
            .iter()
            .map(|c| field(&c.name, false))
            .collect::<Vec<_>>()
            .join(&sep.to_string()),
    );
    out.push('\n');
    for &i in rows {
        out.push_str(
            &r.rows[i]
                .iter()
                .map(|c| field(&c.text, c.null))
                .collect::<Vec<_>>()
                .join(&sep.to_string()),
        );
        out.push('\n');
    }
    out
}

fn json_value(c: &Cell, kind: ColKind) -> String {
    if c.null {
        return "null".into();
    }
    match kind {
        ColKind::Number if serde_json::from_str::<serde_json::Number>(&c.text).is_ok() => {
            c.text.clone()
        }
        ColKind::Bool => match c.text.to_ascii_lowercase().as_str() {
            "true" | "1" => "true".into(),
            "false" | "0" => "false".into(),
            _ => json_string(&c.text),
        },
        _ => json_string(&c.text),
    }
}

fn json(r: &ResultSet, rows: &[usize]) -> String {
    let mut out = String::from("[\n");
    for (n, &i) in rows.iter().enumerate() {
        out.push_str("  {");
        let fields: Vec<String> = r
            .columns
            .iter()
            .zip(&r.rows[i])
            .map(|(c, cell)| format!("{}: {}", json_string(&c.name), json_value(cell, c.kind)))
            .collect();
        out.push_str(&fields.join(", "));
        out.push('}');
        out.push_str(if n + 1 < rows.len() { ",\n" } else { "\n" });
    }
    out.push_str("]\n");
    out
}

fn markdown(r: &ResultSet, rows: &[usize]) -> String {
    let esc = |t: &str| t.replace('|', "\\|").replace(['\n', '\r'], " ");
    let mut out = format!(
        "| {} |\n",
        r.columns
            .iter()
            .map(|c| esc(&c.name))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    out.push_str(&format!(
        "|{}|\n",
        r.columns
            .iter()
            .map(|c| if c.kind.is_numeric() {
                " ---: "
            } else {
                " --- "
            })
            .collect::<Vec<_>>()
            .join("|")
    ));
    for &i in rows {
        out.push_str(&format!(
            "| {} |\n",
            r.rows[i]
                .iter()
                .map(|c| esc(c.shown()))
                .collect::<Vec<_>>()
                .join(" | ")
        ));
    }
    out
}

/// A value as a SQL literal.
pub fn sql_literal(c: &Cell, kind: ColKind) -> String {
    if c.null {
        return "NULL".into();
    }
    match kind {
        ColKind::Number if c.text.parse::<f64>().is_ok_and(f64::is_finite) => c.text.clone(),
        ColKind::Bool if matches!(c.text.to_ascii_lowercase().as_str(), "true" | "false") => {
            c.text.to_ascii_uppercase()
        }
        _ => format!("'{}'", c.text.replace('\'', "''")),
    }
}

/// A value as a literal of `d` for an `INSERT`: a binary value the result holds only as its
/// size (`(12 bytes)`) is NULL, saying so.
fn insert_literal(c: &Cell, kind: ColKind, d: Dialect) -> String {
    crate::dbdata::literal(d, c, kind)
}

/// `table` is as the statement named it (quoted as needed).
fn sql_inserts(r: &ResultSet, rows: &[usize], table: &str, d: Dialect) -> String {
    let table = if table.trim().is_empty() {
        "table_name"
    } else {
        table
    };
    let cols = r
        .columns
        .iter()
        .map(|c| d.quote_ident(&c.name, false))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = String::new();
    for &i in rows {
        let vals = r.rows[i]
            .iter()
            .zip(&r.columns)
            .map(|(c, col)| insert_literal(c, col.kind, d))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("INSERT INTO {table} ({cols}) VALUES ({vals});\n"));
    }
    out
}

fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Characters XML 1.0 cannot hold.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// The column letters of a 0-based index: `A`, `B`, ..., `Z`, `AA`.
fn column_letters(mut n: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// An Excel workbook (one sheet, `Result`) holding `rows` of `r`.
pub fn xlsx(r: &ResultSet, rows: &[usize]) -> Result<Vec<u8>, String> {
    let mut sheet = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
    );
    let text_cell = |at: &str, t: &str| {
        format!(
            "<c r=\"{at}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            xml(t)
        )
    };
    sheet.push_str("<row r=\"1\">");
    for (c, col) in r.columns.iter().enumerate() {
        sheet.push_str(&text_cell(&format!("{}1", column_letters(c)), &col.name));
    }
    sheet.push_str("</row>");
    for (n, &i) in rows.iter().enumerate() {
        let row_no = n + 2;
        sheet.push_str(&format!("<row r=\"{row_no}\">"));
        for (c, (cell, col)) in r.rows[i].iter().zip(&r.columns).enumerate() {
            if cell.null {
                continue;
            }
            let at = format!("{}{row_no}", column_letters(c));
            match col.kind {
                ColKind::Number if cell.text.parse::<f64>().is_ok_and(f64::is_finite) => {
                    sheet.push_str(&format!("<c r=\"{at}\"><v>{}</v></c>", cell.text))
                }
                ColKind::Bool => sheet.push_str(&format!(
                    "<c r=\"{at}\" t=\"b\"><v>{}</v></c>",
                    u8::from(matches!(
                        cell.text.to_ascii_lowercase().as_str(),
                        "true" | "1"
                    ))
                )),
                _ => sheet.push_str(&text_cell(&at, &cell.text)),
            }
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let parts: [(&str, String); 5] = [
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>".into()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>".into()),
        ("xl/workbook.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Result\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>".into()),
        ("xl/_rels/workbook.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>".into()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in &parts {
            zip.start_file(*name, options).map_err(|e| e.to_string())?;
            zip.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        }
        zip.finish().map_err(|e| e.to_string())?;
    }
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlrun::result::Column;

    fn sample() -> ResultSet {
        ResultSet {
            columns: vec![
                Column {
                    name: "id".into(),
                    kind: ColKind::Number,
                },
                Column {
                    name: "name".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "ok".into(),
                    kind: ColKind::Bool,
                },
            ],
            rows: vec![
                vec![
                    Cell::text("1"),
                    Cell::text("Ada, \"the\" first"),
                    Cell::text("true"),
                ],
                vec![Cell::text("2"), Cell::null(), Cell::text("false")],
                vec![
                    Cell::text("3"),
                    Cell::text("O'Brien | line\nbreak"),
                    Cell::null(),
                ],
            ],
            ..Default::default()
        }
    }

    #[test]
    fn csv_quotes_what_needs_it() {
        let t = to_text(&sample(), None, Format::Csv, "", Dialect::Sqlite).unwrap();
        assert_eq!(t.lines().next(), Some("id,name,ok"));
        assert!(t.contains("1,\"Ada, \"\"the\"\" first\",true"));
        assert!(t.contains("\"O'Brien | line\nbreak\""));
        let only: Vec<usize> = vec![1];
        assert_eq!(
            to_text(&sample(), Some(&only), Format::Csv, "", Dialect::Sqlite).unwrap(),
            "id,name,ok\n2,,false\n"
        );
        assert_eq!(
            to_text(&sample(), Some(&only), Format::Tsv, "", Dialect::Sqlite).unwrap(),
            "id\tname\tok\n2\t\tfalse\n"
        );
    }

    #[test]
    fn csv_guards_formula_text_but_not_numbers() {
        assert_eq!(formula_guard("=1+1"), "'=1+1");
        assert_eq!(formula_guard("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(formula_guard("-cmd"), "'-cmd");
        assert_eq!(formula_guard("\tx"), "'\tx");
        assert_eq!(formula_guard("-5"), "-5");
        assert_eq!(formula_guard("+1.5"), "+1.5");
        assert_eq!(formula_guard("plain"), "plain");
        let rs = ResultSet {
            columns: vec![crate::sqlrun::result::Column {
                name: "v".into(),
                kind: ColKind::Text,
            }],
            rows: vec![
                vec![Cell::text("=HYPERLINK(\"x\")")],
                vec![Cell::text("-3")],
            ],
            ..Default::default()
        };
        let t = to_text(&rs, None, Format::Csv, "", Dialect::Sqlite).unwrap();
        assert_eq!(t, "v\n\"'=HYPERLINK(\"\"x\"\")\"\n-3\n");
    }

    #[test]
    fn json_is_valid_and_typed() {
        let t = to_text(&sample(), None, Format::Json, "", Dialect::Sqlite).unwrap();
        let v: serde_json::Value = serde_json::from_str(&t).expect("valid JSON");
        assert_eq!(v[0]["id"], 1);
        assert_eq!(v[0]["name"], "Ada, \"the\" first");
        assert_eq!(v[0]["ok"], true);
        assert!(v[1]["name"].is_null());
        assert_eq!(v[2]["name"], "O'Brien | line\nbreak");
        assert!(v[2]["ok"].is_null());
    }

    #[test]
    fn markdown_and_inserts_quote_their_own_way() {
        let m = to_text(&sample(), None, Format::Markdown, "", Dialect::Sqlite).unwrap();
        assert!(m.starts_with("| id | name | ok |\n| ---: | --- | --- |\n"));
        assert!(m.contains("O'Brien \\| line break"));
        assert!(m.contains("[NULL]"));
        let s = to_text(
            &sample(),
            None,
            Format::SqlInsert,
            "people",
            Dialect::Sqlite,
        )
        .unwrap();
        assert_eq!(
            s.lines().next(),
            Some("INSERT INTO people (id, name, ok) VALUES (1, 'Ada, \"the\" first', TRUE);")
        );
        assert!(s.contains("VALUES (2, NULL, FALSE);"));
        assert!(s.contains("'O''Brien | line\nbreak', NULL);"));
        assert!(to_text(&sample(), None, Format::Xlsx, "", Dialect::Sqlite).is_err());
    }

    #[test]
    fn inserts_are_written_in_the_dialect() {
        let r = ResultSet {
            columns: vec![
                Column {
                    name: "order".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "ok".into(),
                    kind: ColKind::Bool,
                },
                Column {
                    name: "data".into(),
                    kind: ColKind::Blob,
                },
            ],
            rows: vec![
                vec![
                    Cell::text(r"C:\it's"),
                    Cell::text("true"),
                    Cell::text("0x4869"),
                ],
                vec![Cell::null(), Cell::text("false"), Cell::text("(12 bytes)")],
            ],
            ..Default::default()
        };
        let ins = |d: Dialect| to_text(&r, None, Format::SqlInsert, "t", d).unwrap();
        let my = ins(Dialect::MySql);
        assert!(
            my.starts_with(
                r"INSERT INTO t (`order`, ok, data) VALUES ('C:\\it''s', TRUE, X'4869');"
            ),
            "{my}"
        );
        assert!(
            my.contains("VALUES (NULL, FALSE, NULL /* (12 bytes) */);"),
            "{my}"
        );
        let pg = ins(Dialect::Postgres);
        assert!(pg.starts_with(r#"INSERT INTO t ("order", ok, data) VALUES ('C:\it''s', TRUE, decode('4869', 'hex'));"#), "{pg}");
        assert!(ins(Dialect::Sqlite).contains(r"VALUES ('C:\it''s', TRUE, X'4869');"));
        assert!(ins(Dialect::Generic).contains(r"VALUES ('C:\it''s', 'TRUE', 0x4869);"));
        assert!(ins(Dialect::DuckDb).contains(r"'\x48\x69'::BLOB"));
    }

    #[test]
    fn json_exports_quote_numbers_that_are_not_json_literals() {
        let r = ResultSet {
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
        let text = to_text(&r, None, Format::Json, "", Dialect::Sqlite).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value,
            serde_json::json!([
                {"n": "+1"}, {"n": "01"}, {"n": ".5"}, {"n": "1."}, {"n": "NaN"},
                {"n": 1.5}, {"n": -2}, {"n": 1000.0}
            ])
        );
    }

    #[test]
    fn a_workbook_has_its_parts_and_the_cells_as_xml() {
        let bytes = xlsx(&sample(), &[0, 1, 2]).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        for part in [
            "[Content_Types].xml",
            "_rels/.rels",
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/worksheets/sheet1.xml",
        ] {
            assert!(z.by_name(part).is_ok(), "{part}");
        }
        let mut sheet = String::new();
        std::io::Read::read_to_string(
            &mut z.by_name("xl/worksheets/sheet1.xml").unwrap(),
            &mut sheet,
        )
        .unwrap();
        assert!(
            sheet.contains(
                "<c r=\"A1\" t=\"inlineStr\"><is><t xml:space=\"preserve\">id</t></is></c>"
            )
        );
        assert!(sheet.contains("<c r=\"A2\"><v>1</v></c>"));
        assert!(sheet.contains("Ada, &quot;the&quot; first"));
        assert!(sheet.contains("<c r=\"C2\" t=\"b\"><v>1</v></c>"));
        assert!(!sheet.contains("r=\"B3\""), "NULL is an empty cell");
    }

    #[test]
    fn a_workbook_is_read_back_by_the_importer_with_the_same_cells() {
        let bytes = xlsx(&sample(), &[0, 1, 2]).unwrap();
        let t = crate::dbdata::import::read_xlsx(&bytes, 0, true).unwrap();
        assert_eq!(t.columns, ["id", "name", "ok"]);
        let cell = |s: &str| Some(s.to_string());
        assert_eq!(
            t.rows,
            [
                vec![cell("1"), cell("Ada, \"the\" first"), cell("true")],
                vec![cell("2"), None, cell("false")],
                vec![cell("3"), cell("O'Brien | line\nbreak"), None],
            ]
        );
    }

    #[test]
    fn column_letters_count_like_a_spreadsheet() {
        assert_eq!(column_letters(0), "A");
        assert_eq!(column_letters(25), "Z");
        assert_eq!(column_letters(26), "AA");
        assert_eq!(column_letters(27 * 26 + 25), "AAZ");
    }

    #[test]
    fn files_take_their_format_from_the_extension() {
        let dir = std::env::temp_dir().join(format!("sqlrun_export_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = sample();
        for (name, expect) in [
            ("a.csv", Format::Csv),
            ("a.json", Format::Json),
            ("a.md", Format::Markdown),
            ("a.sql", Format::SqlInsert),
            ("a.xlsx", Format::Xlsx),
            ("a.tsv", Format::Tsv),
            ("a.unknown", Format::Csv),
        ] {
            let path = dir.join(name);
            assert_eq!(
                to_file(&r, None, &path, None, "t", Dialect::Sqlite).unwrap(),
                expect,
                "{name}"
            );
            assert!(std::fs::metadata(&path).unwrap().len() > 20);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
