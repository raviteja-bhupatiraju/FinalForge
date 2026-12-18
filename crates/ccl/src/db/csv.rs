//! `CSVDataSet`: a delimited text file as a dataset, comma-separated by
//! default and tab-separated (or `;` / `|`) through `Separator`.  Column
//! types are inferred from the values (whole numbers, numbers, True /
//! False, text); a change rewrites the file.  The engine (`csv`) is the
//! `db-csv` feature's.

use super::{Backend, engine};
use crate::app::App;

crate::ccl_enum! {
    /// `CSVDataSet.Separator`.
    pub enum Separator {
        Comma => "sepComma",
        Tab => "sepTab",
        Semicolon => "sepSemicolon",
        Pipe => "sepPipe",
    }
}

impl Separator {
    pub fn byte(self) -> u8 {
        match self {
            Separator::Comma => b',',
            Separator::Tab => b'\t',
            Separator::Semicolon => b';',
            Separator::Pipe => b'|',
        }
    }
    /// The usual separator of a file named `path` (`.tsv` and `.tab` are
    /// tab-separated).
    pub fn for_path(path: &str) -> Separator {
        let ext = std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "tsv" | "tab") {
            Separator::Tab
        } else {
            Separator::Comma
        }
    }
}

super::data_set_component! {
    /// `CSVDataSet`: a CSV (or TSV) file's rows.
    CSVDataSet, "CSVDataSet" {
        file_name: String = String::new(),
        separator: Separator = Separator::Comma,
        /// `HasHeader`: the first row names the columns.
        has_header: bool = true,
        /// `FileLocation` and `LocationPrompt`: the file at run time (see
        /// [`super::location`]).
        location: super::location::FileLocation = Default::default(),
    }
    published {
        #[meta(editor = "file", filter = "CSV and TSV files (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt|All files (*.*)|*.*")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.file_name = v; }
        FileLocation: Str { get(s) s.location.location.clone(); set(s, v) s.set_file_location(v); }
        LocationPrompt: Ident { get(s) s.location.prompt; set(s, v) s.set_location_prompt(v); }
        Separator: Ident { get(s) s.separator; set(s, v) s.separator = v; }
        HasHeader: Bool { get(s) s.has_header; set(s, v) s.has_header = v; }
    }
}

impl super::DataSet for CSVDataSet {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, _app: &App) -> Result<Box<dyn Backend>, String> {
        let file = super::location::database_file(
            self.base.name(),
            self.base.is_designing(),
            None,
            &self.file_name,
            &self.location,
        )?;
        if file.is_empty() {
            return Err("FileName is empty".into());
        }
        let params = [
            ("file", file),
            ("separator", (self.separator.byte() as char).to_string()),
            (
                "header",
                if self.has_header { "1" } else { "0" }.to_string(),
            ),
        ];
        engine::open("csv", &params.map(|(k, v)| (k.to_string(), v)))
    }
    fn prepare_open(&mut self, app: &mut App) {
        super::location::prepare_file_data_set(
            app,
            self.base.name(),
            self.base.is_designing(),
            &self.file_name,
            &mut self.location,
        );
    }
}

impl CSVDataSet {
    /// `FileLocation`: where the file is at run time (placeholders as in
    /// [`super::location::expand`]).
    pub fn set_file_location(&mut self, v: impl Into<String>) {
        self.location.location = v.into();
        self.location.reset();
    }
    /// `LocationPrompt`.
    pub fn set_location_prompt(&mut self, v: super::location::LocationPrompt) {
        self.location.prompt = v;
        self.location.reset();
    }
}

/// The `csv` engine.
#[cfg(feature = "db-csv")]
pub(crate) mod native {
    use crate::db::engine::param;
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row};

    /// A file (`file`, `separator`, `header` `1`/`0`).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        Ok(Box::new(CsvFile {
            path: param(params, "file").to_string(),
            separator: param(params, "separator").bytes().next().unwrap_or(b','),
            has_header: param(params, "header") != "0",
        }))
    }

    /// A CSV file.
    pub struct CsvFile {
        pub path: String,
        pub separator: u8,
        pub has_header: bool,
    }

    /// The type every value of a column fits.
    fn infer<'a>(values: impl Iterator<Item = &'a str>) -> FieldKind {
        let (mut int, mut float, mut boolean, mut any) = (true, true, true, false);
        for v in values {
            let t = v.trim();
            if t.is_empty() {
                continue;
            }
            any = true;
            int &= t.parse::<i64>().is_ok();
            float &= t.parse::<f64>().is_ok();
            boolean &= t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false");
            if !int && !float && !boolean {
                break;
            }
        }
        match (any, int, float, boolean) {
            (false, ..) => FieldKind::Text,
            (_, true, ..) => FieldKind::Integer,
            (_, _, true, _) => FieldKind::Float,
            (_, _, _, true) => FieldKind::Boolean,
            _ => FieldKind::Text,
        }
    }

    impl Backend for CsvFile {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let mut reader = ::csv::ReaderBuilder::new()
                .delimiter(self.separator)
                .has_headers(self.has_header)
                .flexible(true)
                .from_path(&self.path)
                .map_err(|e| format!("{}: {e}", self.path))?;
            let records: Vec<Vec<String>> = reader
                .records()
                .map(|r| r.map(|r| r.iter().map(str::to_string).collect()))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("{}: {e}", self.path))?;
            let width = records.iter().map(Vec::len).max().unwrap_or(0);
            let names: Vec<String> = if self.has_header {
                let h = reader.headers().map_err(|e| e.to_string())?;
                (0..width.max(h.len()))
                    .map(|i| {
                        h.get(i)
                            .filter(|n| !n.trim().is_empty())
                            .map_or_else(|| format!("Column{}", i + 1), str::to_string)
                    })
                    .collect()
            } else {
                (0..width).map(|i| format!("Column{}", i + 1)).collect()
            };
            let fields: Vec<Field> = names
                .into_iter()
                .enumerate()
                .map(|(i, n)| {
                    Field::new(
                        n,
                        infer(records.iter().filter_map(|r| r.get(i).map(String::as_str))),
                    )
                })
                .collect();
            let rows = records
                .into_iter()
                .map(|r| Row {
                    key: None,
                    values: fields
                        .iter()
                        .enumerate()
                        .map(|(i, f)| {
                            r.get(i).map_or(FieldValue::Null, |v| {
                                FieldValue::parse(f.kind, v)
                                    .unwrap_or_else(|_| FieldValue::Text(v.clone()))
                            })
                        })
                        .collect(),
                })
                .collect();
            Ok((fields, rows))
        }
        fn whole_table(&self) -> bool {
            true
        }
        fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
            // Written beside the file, then moved over it: a failure keeps the old file.
            let tmp = crate::fsutil::temp_sibling(std::path::Path::new(&self.path));
            let result = (|| -> Result<(), String> {
                let mut w = ::csv::WriterBuilder::new()
                    .delimiter(self.separator)
                    .from_path(&tmp)
                    .map_err(|e| format!("{}: {e}", tmp.display()))?;
                if self.has_header {
                    w.write_record(fields.iter().map(|f| f.name.as_str()))
                        .map_err(|e| e.to_string())?;
                }
                for r in rows {
                    w.write_record(r.values.iter().map(FieldValue::display))
                        .map_err(|e| e.to_string())?;
                }
                w.flush().map_err(|e| e.to_string())?;
                drop(w);
                std::fs::rename(&tmp, &self.path).map_err(|e| format!("{}: {e}", self.path))
            })();
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            result
        }
    }
}
