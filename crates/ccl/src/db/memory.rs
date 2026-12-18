//! `MemDataSet`: records in memory (Lazarus' `TBufDataset`/`TMemDataset`,
//! Delphi's `TFDMemTable`/`TClientDataSet`).  Its fields are its
//! `FieldDefs` (`CreateDataSet`), or those of the file it loads
//! (`LoadFromFile`: JSON or CCL's binary form, also a JSON array of
//! objects), or of another dataset (`CopyFromDataSet`).  It needs no
//! engine.

use super::bridge::{Reader, Writer};
use super::fields::FieldType;
use super::{Backend, Field, FieldKind, FieldValue, Row};
use crate::app::App;
use crate::collection::{Collection, CollectionItem};

/// `TFieldDef`: a field of a `MemDataSet`.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDef {
    pub name: String,
    pub data_type: FieldType,
    /// `Size` of a text field (kept; not enforced).
    pub size: i32,
    /// `Required`: a record without a value is not posted.
    pub required: bool,
}

impl Default for FieldDef {
    fn default() -> Self {
        FieldDef {
            name: String::new(),
            data_type: FieldType::String,
            size: 0,
            required: false,
        }
    }
}

impl FieldDef {
    pub fn new(name: &str, data_type: FieldType) -> Self {
        FieldDef {
            name: name.into(),
            data_type,
            ..Default::default()
        }
    }
    pub fn field(&self) -> Field {
        Field::new(self.name.clone(), self.data_type.kind())
    }
}

impl CollectionItem for FieldDef {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "FieldDef".into()
        } else {
            self.name.clone()
        }
    }
}

crate::published! {
    impl FieldDef {
        Name: Str (name);
        DataType: Ident (data_type);
        Size: Int (size);
        Required: Bool (required);
    }
}

/// The records of a `MemDataSet`: they live in the dataset, so loading
/// is giving them once and writing is a no-op.
pub struct MemBackend {
    initial: Option<(Vec<Field>, Vec<Row>)>,
}

impl MemBackend {
    pub fn new(fields: Vec<Field>, rows: Vec<Row>) -> Self {
        MemBackend {
            initial: Some((fields, rows)),
        }
    }
}

impl Backend for MemBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        self.initial
            .take()
            .ok_or_else(|| "the records are in the dataset".to_string())
    }
    fn reloads(&self) -> bool {
        false
    }
    fn update(&mut self, _fields: &[Field], _old: &Row, _new: &[FieldValue]) -> Result<(), String> {
        Ok(())
    }
    fn insert(&mut self, _fields: &[Field], _new: &[FieldValue]) -> Result<Option<i64>, String> {
        Ok(None)
    }
    fn delete(&mut self, _fields: &[Field], _row: &Row) -> Result<(), String> {
        Ok(())
    }
}

super::data_set_component! {
    /// `MemDataSet`: records in memory.
    MemDataSet, "MemDataSet" {
        /// `FieldDefs`: the fields `CreateDataSet` makes.
        field_defs: Collection<FieldDef> = Collection::new(),
        /// `FileName`: loaded on open (when it exists), saved by
        /// `SaveToFile` without a name.
        file_name: String = String::new(),
    }
    published {
        FieldDefs: Collection (field_defs);
        #[meta(editor = "file")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.file_name = v; }
    }
}

impl MemDataSet {
    /// The fields of the `FieldDefs`.
    fn def_fields(&self) -> Vec<Field> {
        self.field_defs
            .iter()
            .filter(|d| !d.name.is_empty())
            .map(FieldDef::field)
            .collect()
    }
    /// Opens on `fields` and `rows` (no events: the dataset is not in an
    /// operation).
    fn open_with(&mut self, fields: Vec<Field>, rows: Vec<Row>) -> Result<(), String> {
        let virt = self
            .persistent_fields
            .iter()
            .filter(|p| p.is_virtual())
            .map(super::PersistentField::virtual_field)
            .collect();
        self.core.close();
        self.core.set_virtual_fields(virt);
        self.core.open(Box::new(MemBackend::new(fields, rows)))
    }
    /// `CreateDataSet`: opens empty, with the fields of `FieldDefs`.
    pub fn create_data_set(&mut self) -> Result<(), String> {
        let fields = self.def_fields();
        if fields.is_empty() {
            return Err("FieldDefs is empty".into());
        }
        self.open_with(fields, Vec::new())
    }
    /// `EmptyDataSet`: every record removed.
    pub fn empty_data_set(&mut self) -> Result<(), String> {
        let fields = self.stored_fields();
        self.open_with(fields, Vec::new())
    }
    /// The stored fields (open or not).
    fn stored_fields(&self) -> Vec<Field> {
        if self.core.active() {
            self.core.fields()[..self.core.stored_field_count()].to_vec()
        } else {
            self.def_fields()
        }
    }
    /// The records with the stored fields only.
    fn stored_rows(&self) -> Vec<Row> {
        let n = self.core.stored_field_count();
        self.core
            .rows()
            .iter()
            .map(|r| Row {
                key: None,
                values: r.values[..n].to_vec(),
            })
            .collect()
    }
    /// The records' field definitions taken from `fields`.
    fn defs_from(&mut self, fields: &[Field]) {
        self.field_defs.clear();
        for f in fields {
            self.field_defs
                .push(FieldDef::new(&f.name, FieldType::of_kind(f.kind)));
        }
    }
    /// Opens with `fields` (made its `FieldDefs`) and `rows` (a query's
    /// result: `LocalSQL`, `BatchMove`).
    pub fn load_records(&mut self, fields: Vec<Field>, rows: Vec<Row>) -> Result<(), String> {
        self.defs_from(&fields);
        self.open_with(fields, rows)
    }
    /// `CopyFromDataSet`: the fields of `source` (and, with `copy_data`,
    /// the records it shows) as this dataset's, opened.
    pub fn copy_from_data_set(
        &mut self,
        source: &super::DataSetCore,
        copy_data: bool,
    ) -> Result<(), String> {
        if !source.active() {
            return Err("the source dataset is not open".into());
        }
        let n = source.stored_field_count();
        let fields = source.fields()[..n].to_vec();
        let rows = if copy_data {
            source
                .records()
                .map(|r| Row {
                    key: None,
                    values: r.values[..n].to_vec(),
                })
                .collect()
        } else {
            Vec::new()
        };
        self.defs_from(&fields);
        self.open_with(fields, rows)
    }
    /// The records as JSON: `{"fields": [{"name", "type"}], "rows": [[...]]}`.
    pub fn to_json(&self) -> String {
        let fields = self.stored_fields();
        let types: Vec<FieldType> = fields
            .iter()
            .map(|f| {
                self.field_defs
                    .iter()
                    .find(|d| d.name.eq_ignore_ascii_case(&f.name))
                    .map_or(FieldType::of_kind(f.kind), |d| d.data_type)
            })
            .collect();
        let mut out = String::from("{\"fields\":[");
        for (i, (f, t)) in fields.iter().zip(&types).enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":{},\"type\":\"{}\"}}",
                json_string(&f.name),
                crate::types::EnumValue::ident(*t)
            ));
        }
        out.push_str("],\"rows\":[");
        for (i, r) in self.stored_rows().iter().enumerate() {
            out.push_str(if i > 0 { ",\n[" } else { "\n[" });
            for (k, v) in r.values.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                out.push_str(&json_value(v));
            }
            out.push(']');
        }
        out.push_str("]}\n");
        out
    }
    /// Loads JSON: what [`MemDataSet::to_json`] writes, or an array of
    /// objects (`[{"id": 1, "name": "Ada"}]`, the fields inferred).
    pub fn load_from_json(&mut self, text: &str) -> Result<(), String> {
        let (fields, rows, types) = parse_records(text)?;
        self.field_defs.clear();
        for (f, t) in fields.iter().zip(types) {
            self.field_defs.push(FieldDef::new(&f.name, t));
        }
        self.open_with(fields, rows)
    }
    /// The records in CCL's binary form.
    pub fn to_binary(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.0.extend_from_slice(MAGIC);
        w.fields(&self.stored_fields()).rows(&self.stored_rows());
        w.0
    }
    /// Loads CCL's binary form.
    pub fn load_from_binary(&mut self, data: &[u8]) -> Result<(), String> {
        let body = data.strip_prefix(MAGIC).ok_or("not a MemDataSet file")?;
        let mut r = Reader::new(body);
        let (fields, rows) = (r.fields()?, r.rows()?);
        self.defs_from(&fields);
        self.open_with(fields, rows)
    }
    /// `SaveToFile`: JSON for a `.json` file, else the binary form.
    pub fn save_to_file(&self, path: &str) -> Result<(), String> {
        let data = if is_json(path) {
            self.to_json().into_bytes()
        } else {
            self.to_binary()
        };
        std::fs::write(path, data).map_err(|e| format!("{path}: {e}"))
    }
    /// `LoadFromFile`: JSON or the binary form (by content).
    pub fn load_from_file(&mut self, path: &str) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        if data.starts_with(MAGIC) {
            self.load_from_binary(&data)
        } else {
            self.load_from_json(&String::from_utf8(data).map_err(|e| format!("{path}: {e}"))?)
        }
    }
}

impl super::DataSet for MemDataSet {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, _app: &App) -> Result<Box<dyn Backend>, String> {
        if !self.file_name.is_empty() && std::path::Path::new(&self.file_name).exists() {
            let data =
                std::fs::read(&self.file_name).map_err(|e| format!("{}: {e}", self.file_name))?;
            let (fields, rows) = if let Some(body) = data.strip_prefix(MAGIC) {
                let mut r = Reader::new(body);
                (r.fields()?, r.rows()?)
            } else {
                let (f, r, _) = parse_records(&String::from_utf8_lossy(&data))?;
                (f, r)
            };
            return Ok(Box::new(MemBackend::new(fields, rows)));
        }
        let fields = self.def_fields();
        if fields.is_empty() {
            return Err("FieldDefs is empty".into());
        }
        Ok(Box::new(MemBackend::new(fields, Vec::new())))
    }
    fn required_fields(&self) -> Vec<String> {
        self.field_defs
            .iter()
            .filter(|d| d.required)
            .map(|d| d.name.clone())
            .collect()
    }
}

const MAGIC: &[u8] = b"RCLMEM1\0";

fn is_json(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

/// `s` as a JSON string.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value as JSON (a BLOB: its bytes in hex).
pub fn json_value(v: &FieldValue) -> String {
    match v {
        FieldValue::Null => "null".into(),
        FieldValue::Integer(i) => i.to_string(),
        FieldValue::Float(f) if f.is_finite() => {
            let s = f.to_string();
            if s.contains(['.', 'e', 'E']) {
                s
            } else {
                format!("{s}.0")
            }
        }
        FieldValue::Float(_) => "null".into(),
        FieldValue::Boolean(b) => b.to_string(),
        FieldValue::Text(s) => json_string(s),
        FieldValue::Blob(b) => {
            json_string(&b.iter().map(|x| format!("{x:02x}")).collect::<String>())
        }
        // A string, so every digit and the zone survive reading it back.
        #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
        other => json_string(&other.display()),
    }
}

/// A parsed JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    /// As a field value of type `kind`.
    fn to_value(&self, kind: FieldKind) -> FieldValue {
        match (self, kind) {
            (Json::Null, _) => FieldValue::Null,
            // By bytes: text that is not hex must not slice inside a character.
            (Json::Str(s), FieldKind::Blob) => FieldValue::Blob(
                s.as_bytes()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter_map(|p| {
                        std::str::from_utf8(p)
                            .ok()
                            .and_then(|h| u8::from_str_radix(h, 16).ok())
                    })
                    .collect(),
            ),
            (Json::Str(s), k) if k != FieldKind::Text => {
                FieldValue::parse(k, s).unwrap_or_else(|_| FieldValue::Text(s.clone()))
            }
            (Json::Str(s), _) => FieldValue::Text(s.clone()),
            #[cfg(feature = "db-decimal")]
            (Json::Int(i), FieldKind::Decimal | FieldKind::Currency) => {
                FieldValue::Decimal(crate::db::Decimal::from_i64(*i))
            }
            #[cfg(feature = "db-decimal")]
            (Json::Num(f), FieldKind::Decimal | FieldKind::Currency) => {
                crate::db::Decimal::from_f64(*f)
                    .map_or_else(|| FieldValue::Text(f.to_string()), FieldValue::Decimal)
            }
            (Json::Bool(b), FieldKind::Text) => FieldValue::Text(b.to_string()),
            (Json::Bool(b), _) => FieldValue::Boolean(*b),
            (Json::Int(i), FieldKind::Float) => FieldValue::Float(*i as f64),
            (Json::Int(i), FieldKind::Text) => FieldValue::Text(i.to_string()),
            (Json::Int(i), FieldKind::Boolean) => FieldValue::Boolean(*i != 0),
            (Json::Int(i), _) => FieldValue::Integer(*i),
            (Json::Num(f), FieldKind::Integer) if f.fract() == 0.0 && f.abs() < 9.2e18 => {
                FieldValue::Integer(*f as i64)
            }
            (Json::Num(f), FieldKind::Text) => FieldValue::Text(f.to_string()),
            (Json::Num(f), _) => FieldValue::Float(*f),
            (other, _) => FieldValue::Text(other.to_text()),
        }
    }
    /// Compact JSON text.
    pub fn to_text(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Int(i) => i.to_string(),
            Json::Num(f) => json_value(&FieldValue::Float(*f)),
            Json::Str(s) => json_string(s),
            Json::Arr(a) => format!(
                "[{}]",
                a.iter().map(Json::to_text).collect::<Vec<_>>().join(",")
            ),
            Json::Obj(m) => format!(
                "{{{}}}",
                m.iter()
                    .map(|(k, v)| format!("{}:{}", json_string(k), v.to_text()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
    /// The field type a value suggests.
    fn kind(&self) -> Option<FieldKind> {
        Some(match self {
            Json::Null => return None,
            Json::Bool(_) => FieldKind::Boolean,
            Json::Int(_) => FieldKind::Integer,
            Json::Num(_) => FieldKind::Float,
            _ => FieldKind::Text,
        })
    }
}

/// Parses JSON text.
pub fn parse_json(text: &str) -> Result<Json, String> {
    let mut p = JsonParser {
        c: text.as_bytes(),
        at: 0,
        depth: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.at < p.c.len() {
        return Err(format!("JSON: unexpected text at {}", p.at));
    }
    Ok(v)
}

struct JsonParser<'a> {
    c: &'a [u8],
    at: usize,
    /// Arrays and objects open: bounded, so a file of `[[[[...` cannot
    /// overflow the stack.
    depth: usize,
}

/// The deepest nesting of arrays and objects read.
const MAX_JSON_DEPTH: usize = 256;

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.at < self.c.len() && self.c[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("JSON: {what} at {}", self.at))
    }
    fn eat(&mut self, b: u8) -> bool {
        self.ws();
        let yes = self.c.get(self.at) == Some(&b);
        self.at += usize::from(yes);
        yes
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        if matches!(self.c.get(self.at), Some(b'{' | b'[')) {
            if self.depth >= MAX_JSON_DEPTH {
                return self.err("too deeply nested");
            }
            self.depth += 1;
            let r = self.nested();
            self.depth -= 1;
            return r;
        }
        self.scalar()
    }

    /// An object or an array.
    fn nested(&mut self) -> Result<Json, String> {
        match self.c.get(self.at) {
            None => self.err("unexpected end"),
            Some(b'{') => {
                self.at += 1;
                let mut m = Vec::new();
                if self.eat(b'}') {
                    return Ok(Json::Obj(m));
                }
                loop {
                    self.ws();
                    let Json::Str(k) = self.value()? else {
                        return self.err("expected a key");
                    };
                    if !self.eat(b':') {
                        return self.err("expected ':'");
                    }
                    m.push((k, self.value()?));
                    if self.eat(b'}') {
                        return Ok(Json::Obj(m));
                    }
                    if !self.eat(b',') {
                        return self.err("expected ','");
                    }
                }
            }
            Some(b'[') => {
                self.at += 1;
                let mut a = Vec::new();
                if self.eat(b']') {
                    return Ok(Json::Arr(a));
                }
                loop {
                    a.push(self.value()?);
                    if self.eat(b']') {
                        return Ok(Json::Arr(a));
                    }
                    if !self.eat(b',') {
                        return self.err("expected ','");
                    }
                }
            }
            _ => self.scalar(),
        }
    }

    /// A string, number, `true`, `false` or `null`.
    fn scalar(&mut self) -> Result<Json, String> {
        match self.c.get(self.at) {
            None => self.err("unexpected end"),
            Some(b'"') => {
                self.at += 1;
                let mut s: Vec<u8> = Vec::new();
                loop {
                    match self.c.get(self.at) {
                        None => return self.err("a string has no end"),
                        Some(b'"') => {
                            self.at += 1;
                            break;
                        }
                        Some(b'\\') => {
                            let e = *self.c.get(self.at + 1).ok_or("JSON: a string has no end")?;
                            self.at += 2;
                            match e {
                                b'n' => s.push(b'\n'),
                                b't' => s.push(b'\t'),
                                b'r' => s.push(b'\r'),
                                b'b' => s.push(8),
                                b'f' => s.push(12),
                                b'u' => {
                                    let hex = |p: &mut Self| -> Result<u32, String> {
                                        let h =
                                            p.c.get(p.at..p.at + 4)
                                                .ok_or("JSON: a short \\u escape")?;
                                        p.at += 4;
                                        u32::from_str_radix(
                                            std::str::from_utf8(h).map_err(|e| e.to_string())?,
                                            16,
                                        )
                                        .map_err(|e| e.to_string())
                                    };
                                    let mut cp = hex(self)?;
                                    // A surrogate pair.
                                    if (0xD800..0xDC00).contains(&cp)
                                        && self.c.get(self.at..self.at + 2) == Some(b"\\u")
                                    {
                                        self.at += 2;
                                        let lo = hex(self)?;
                                        cp = 0x10000
                                            + ((cp - 0xD800) << 10)
                                            + (lo.wrapping_sub(0xDC00) & 0x3FF);
                                    }
                                    let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                                    s.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                                }
                                other => s.push(other),
                            }
                        }
                        Some(&b) => {
                            s.push(b);
                            self.at += 1;
                        }
                    }
                }
                String::from_utf8(s)
                    .map(Json::Str)
                    .map_err(|e| e.to_string())
            }
            Some(b't') if self.c[self.at..].starts_with(b"true") => {
                self.at += 4;
                Ok(Json::Bool(true))
            }
            Some(b'f') if self.c[self.at..].starts_with(b"false") => {
                self.at += 5;
                Ok(Json::Bool(false))
            }
            Some(b'n') if self.c[self.at..].starts_with(b"null") => {
                self.at += 4;
                Ok(Json::Null)
            }
            Some(_) => {
                let start = self.at;
                while self.at < self.c.len()
                    && matches!(
                        self.c[self.at],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.at += 1;
                }
                let t = std::str::from_utf8(&self.c[start..self.at]).unwrap_or_default();
                if t.is_empty() {
                    return self.err("unexpected character");
                }
                t.parse::<i64>()
                    .map(Json::Int)
                    .or_else(|_| t.parse::<f64>().map(Json::Num))
                    .map_err(|_| format!("JSON: '{t}' is not a number"))
            }
        }
    }
}

/// Fields, records and the fields' types, as [`parse_records`] reads them.
pub type ParsedRecords = (Vec<Field>, Vec<Row>, Vec<FieldType>);

/// Records from JSON: `{"fields": [...], "rows": [[...]]}`, or an array
/// of objects (fields in order of appearance, types from the values).
pub fn parse_records(text: &str) -> Result<ParsedRecords, String> {
    let json = parse_json(text)?;
    if let (Some(Json::Arr(fs)), rows) = (json.get("fields"), json.get("rows")) {
        let mut fields = Vec::new();
        let mut types = Vec::new();
        for f in fs {
            let Some(Json::Str(name)) = f.get("name") else {
                return Err("a field has no name".into());
            };
            let t = match f.get("type") {
                Some(Json::Str(t)) => {
                    crate::types::EnumValue::from_ident(t).unwrap_or(FieldType::String)
                }
                _ => FieldType::String,
            };
            fields.push(Field::new(name.clone(), t.kind()));
            types.push(t);
        }
        let rows = match rows {
            Some(Json::Arr(rows)) => rows
                .iter()
                .map(|r| match r {
                    Json::Arr(vals) => Ok(Row {
                        key: None,
                        values: fields
                            .iter()
                            .enumerate()
                            .map(|(i, f)| {
                                vals.get(i).map_or(FieldValue::Null, |v| v.to_value(f.kind))
                            })
                            .collect(),
                    }),
                    _ => Err("a row is not an array".to_string()),
                })
                .collect::<Result<_, _>>()?,
            _ => Vec::new(),
        };
        return Ok((fields, rows, types));
    }
    let items = match &json {
        Json::Arr(a) => a.as_slice(),
        Json::Obj(_) => match json.get("data").or_else(|| json.get("records")) {
            Some(Json::Arr(a)) => a.as_slice(),
            _ => return Err("expected an array of records".into()),
        },
        _ => return Err("expected an array of records".into()),
    };
    // Names hashed: a scan per value is quadratic in the field count.
    let mut names: Vec<String> = Vec::new();
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut kinds: Vec<Option<FieldKind>> = Vec::new();
    for item in items {
        let Json::Obj(m) = item else {
            return Err("a record is not an object".into());
        };
        for (k, v) in m {
            let i = *index.entry(k.as_str()).or_insert_with(|| {
                names.push(k.clone());
                kinds.push(None);
                names.len() - 1
            });
            kinds[i] = match (kinds[i], v.kind()) {
                (None, k) => k,
                (Some(a), Some(b)) if a == b => Some(a),
                (Some(FieldKind::Integer), Some(FieldKind::Float))
                | (Some(FieldKind::Float), Some(FieldKind::Integer)) => Some(FieldKind::Float),
                (Some(a), None) => Some(a),
                _ => Some(FieldKind::Text),
            };
        }
    }
    let fields: Vec<Field> = names
        .iter()
        .zip(&kinds)
        .map(|(n, k)| Field::new(n.clone(), k.unwrap_or(FieldKind::Text)))
        .collect();
    let rows = items
        .iter()
        .map(|item| {
            let mut values = vec![None; fields.len()];
            if let Json::Obj(m) = item {
                // The first of a repeated key counts (as `Json::get` finds it).
                for (k, v) in m {
                    if let Some(&i) = index.get(k.as_str())
                        && values[i].is_none()
                    {
                        values[i] = Some(v.to_value(fields[i].kind));
                    }
                }
            }
            Row {
                key: None,
                values: values.into_iter().map(Option::unwrap_or_default).collect(),
            }
        })
        .collect();
    let types = fields.iter().map(|f| FieldType::of_kind(f.kind)).collect();
    Ok((fields, rows, types))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips() {
        let j = parse_json(r#"{"a": [1, -2.5e1, "x\"é\n", true, null], "b": {}}"#).unwrap();
        assert_eq!(
            j.get("a"),
            Some(&Json::Arr(vec![
                Json::Int(1),
                Json::Num(-25.0),
                Json::Str("x\"é\n".into()),
                Json::Bool(true),
                Json::Null
            ]))
        );
        assert_eq!(parse_json(&j.to_text()).unwrap(), j);
        assert!(parse_json("[1,").is_err());
        assert!(parse_json("[1] x").is_err());
        // Deep nesting is an error, not a stack overflow.
        assert!(
            parse_json(&"[".repeat(100_000))
                .unwrap_err()
                .contains("deeply")
        );
        assert!(parse_json(&format!("{}{}", "[".repeat(200), "]".repeat(200))).is_ok());
        assert_eq!(
            Json::Str("é0".into()).to_value(FieldKind::Blob),
            FieldValue::Blob(vec![])
        );
        let (fields, rows, _) =
            parse_records(r#"[{"id": 1, "name": "Ada"}, {"id": 2.5, "ok": true}]"#).unwrap();
        assert_eq!(
            fields
                .iter()
                .map(|f| (f.name.as_str(), f.kind))
                .collect::<Vec<_>>(),
            [
                ("id", FieldKind::Float),
                ("name", FieldKind::Text),
                ("ok", FieldKind::Boolean)
            ]
        );
        assert_eq!(
            rows[1].values,
            [
                FieldValue::Float(2.5),
                FieldValue::Null,
                FieldValue::Boolean(true)
            ]
        );
    }
}
