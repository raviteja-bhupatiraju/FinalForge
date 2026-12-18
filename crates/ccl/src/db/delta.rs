//! Delta persistence (feature `db-delta`): a dataset's records saved with
//! their cached changes (FireDAC's briefcase model) and loaded back, so
//! changes made offline are applied later (`ApplyUpdates` once the
//! database is there again).
//!
//! What is saved: the fields, each record with its [`UpdateStatus`] and,
//! for a changed one, its values before the change, and the deleted
//! records.  Three forms: JSON (`.json`), XML (`.xml`) and CCL's binary
//! form (anything else); loading tells them apart by content.  Strings
//! and streams take them too.
//!
//! Loading needs the dataset open (on its database, or a `MemDataSet`):
//! its records become the saved ones, the changes pending again, and
//! `CachedUpdates` on.

use std::collections::HashMap;
use std::io::{Read, Write};

use super::memory::{Json, json_string, parse_json};
use super::updates::UpdateStatus;
use super::{DataSetCore, Field, FieldKind, FieldValue, Row, params, with_data_set};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::EnumValue;

/// A saved form of a delta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaFormat {
    Json,
    Xml,
    Binary,
}

impl DeltaFormat {
    /// By a file's extension (`.json`, `.xml`, else binary).
    pub fn of_path(path: &str) -> DeltaFormat {
        let ext = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "json" => DeltaFormat::Json,
            "xml" => DeltaFormat::Xml,
            _ => DeltaFormat::Binary,
        }
    }
}

/// A record of a delta.
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaRecord {
    pub status: UpdateStatus,
    pub key: Option<i64>,
    pub values: Vec<FieldValue>,
    /// A changed record's values before the change.
    pub old: Option<Vec<FieldValue>>,
}

/// A dataset's records and their cached changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    pub fields: Vec<Field>,
    pub records: Vec<DeltaRecord>,
    /// The deleted records, as they were.
    pub deleted: Vec<Row>,
}

const MAGIC: &[u8] = b"RCLDLT1\0";

fn kind_name(k: FieldKind) -> &'static str {
    match k {
        FieldKind::Integer => "integer",
        FieldKind::Float => "float",
        FieldKind::Text => "text",
        FieldKind::Boolean => "boolean",
        FieldKind::Blob => "blob",
        #[cfg(feature = "db-decimal")]
        FieldKind::Decimal => "decimal",
        #[cfg(feature = "db-decimal")]
        FieldKind::Currency => "currency",
        #[cfg(feature = "db-datetime")]
        FieldKind::Date => "date",
        #[cfg(feature = "db-datetime")]
        FieldKind::Time => "time",
        #[cfg(feature = "db-datetime")]
        FieldKind::DateTime => "datetime",
        #[cfg(feature = "db-datetime")]
        FieldKind::Timestamp => "timestamp",
        #[cfg(feature = "db-datetime")]
        FieldKind::Guid => "guid",
    }
}

fn kind_of(name: &str) -> FieldKind {
    match name {
        "integer" => FieldKind::Integer,
        "float" => FieldKind::Float,
        "boolean" => FieldKind::Boolean,
        "blob" => FieldKind::Blob,
        #[cfg(feature = "db-decimal")]
        "decimal" => FieldKind::Decimal,
        #[cfg(feature = "db-decimal")]
        "currency" => FieldKind::Currency,
        #[cfg(feature = "db-datetime")]
        "date" => FieldKind::Date,
        #[cfg(feature = "db-datetime")]
        "time" => FieldKind::Time,
        #[cfg(feature = "db-datetime")]
        "datetime" => FieldKind::DateTime,
        #[cfg(feature = "db-datetime")]
        "timestamp" => FieldKind::Timestamp,
        #[cfg(feature = "db-datetime")]
        "guid" => FieldKind::Guid,
        // A type this build has none of: its text.
        _ => FieldKind::Text,
    }
}

fn status_of(name: &str) -> Result<UpdateStatus, String> {
    UpdateStatus::ALL
        .iter()
        .copied()
        .find(|s| s.ident() == name)
        .ok_or_else(|| format!("delta: unknown status {name}"))
}

impl DataSetCore {
    /// The records and their cached changes.
    pub fn delta(&self) -> Delta {
        let stored = self.stored;
        let originals: HashMap<u64, &Row> = self
            .original
            .iter()
            .flatten()
            .map(|(id, r)| (*id, r))
            .collect();
        let records = self
            .ids
            .iter()
            .zip(&self.rows)
            .map(|(id, r)| {
                let values = r.values[..stored.min(r.values.len())].to_vec();
                let (status, old) = match (self.original.is_some(), originals.get(id)) {
                    (false, _) => (UpdateStatus::Unmodified, None),
                    (true, None) => (UpdateStatus::Inserted, None),
                    (true, Some(o)) if o.values != values => {
                        (UpdateStatus::Modified, Some(o.values.clone()))
                    }
                    (true, Some(_)) => (UpdateStatus::Unmodified, None),
                };
                DeltaRecord {
                    status,
                    key: r.key,
                    values,
                    old,
                }
            })
            .collect();
        Delta {
            fields: self.fields[..stored].to_vec(),
            records,
            deleted: self.deleted_records(),
        }
    }

    /// The records and changes of `delta` (its fields matched by name);
    /// `CachedUpdates` on.  The dataset must be open.
    pub fn load_delta(&mut self, delta: &Delta) -> Result<(), String> {
        if !self.active() {
            return Err("open the dataset before loading its changes".into());
        }
        if self.modified() {
            self.state = super::DataSetState::Browse;
            self.buffer.clear();
        }
        let width = self.fields.len();
        let map: Vec<Option<usize>> = self.fields[..self.stored]
            .iter()
            .map(|f| {
                delta
                    .fields
                    .iter()
                    .position(|d| d.name.eq_ignore_ascii_case(&f.name))
            })
            .collect();
        if map.iter().all(Option::is_none) && !delta.fields.is_empty() {
            return Err("the saved changes have none of the dataset's fields".into());
        }
        let pick = |values: &[FieldValue]| -> Vec<FieldValue> {
            let mut v: Vec<FieldValue> = map
                .iter()
                .map(|m| {
                    m.and_then(|k| values.get(k).cloned())
                        .unwrap_or(FieldValue::Null)
                })
                .collect();
            v.resize(width, FieldValue::Null);
            v
        };
        let (mut ids, mut rows, mut original) = (Vec::new(), Vec::new(), Vec::new());
        let stored = self.stored;
        for r in &delta.records {
            let id = self.new_id();
            let values = pick(&r.values);
            match r.status {
                UpdateStatus::Inserted => {}
                UpdateStatus::Modified => original.push((
                    id,
                    Row {
                        key: r.key,
                        values: pick(r.old.as_deref().unwrap_or(&r.values))[..stored].to_vec(),
                    },
                )),
                _ => original.push((
                    id,
                    Row {
                        key: r.key,
                        values: values[..stored].to_vec(),
                    },
                )),
            }
            ids.push(id);
            rows.push(Row { key: r.key, values });
        }
        for d in &delta.deleted {
            let id = self.new_id();
            original.push((
                id,
                Row {
                    key: d.key,
                    values: pick(&d.values)[..stored].to_vec(),
                },
            ));
        }
        self.ids = ids;
        self.rows = rows;
        self.cached_updates = true;
        let changed = delta
            .records
            .iter()
            .any(|r| r.status != UpdateStatus::Unmodified)
            || !delta.deleted.is_empty();
        self.original = changed.then_some(original);
        self.undo_log.clear();
        self.row_errors.clear();
        self.rec_no = 0;
        self.calc_dirty = width > stored;
        self.rebuild_view();
        Ok(())
    }
}

// ---- JSON ---------------------------------------------------------------------

fn encoded(values: &[FieldValue]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|v| json_string(&params::encode(v)))
            .collect::<Vec<_>>()
            .join(",")
    )
}

impl Delta {
    /// As JSON: `{"ccl_delta": 1, "fields": [...], "records": [...],
    /// "deleted": [...]}` (values typed: `"i:5"`, `"s:text"`, `"n:"`).
    pub fn to_json(&self) -> String {
        let fields = self
            .fields
            .iter()
            .map(|f| {
                format!(
                    "{{\"name\":{},\"kind\":\"{}\"}}",
                    json_string(&f.name),
                    kind_name(f.kind)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let records = self
            .records
            .iter()
            .map(|r| {
                let mut o = format!(
                    "{{\"status\":\"{}\",\"key\":{},\"values\":{}",
                    r.status.ident(),
                    r.key.map_or("null".into(), |k| k.to_string()),
                    encoded(&r.values)
                );
                if let Some(old) = &r.old {
                    o.push_str(&format!(",\"old\":{}", encoded(old)));
                }
                o.push('}');
                o
            })
            .collect::<Vec<_>>()
            .join(",\n");
        let deleted = self
            .deleted
            .iter()
            .map(|r| {
                format!(
                    "{{\"key\":{},\"values\":{}}}",
                    r.key.map_or("null".into(), |k| k.to_string()),
                    encoded(&r.values)
                )
            })
            .collect::<Vec<_>>()
            .join(",\n");
        format!(
            "{{\"ccl_delta\":1,\"fields\":[{fields}],\n\"records\":[\n{records}],\n\"deleted\":[\n{deleted}]}}\n"
        )
    }

    pub fn from_json(text: &str) -> Result<Delta, String> {
        let j = parse_json(text)?;
        let get = |o: &Json, k: &str| -> Option<Json> {
            match o {
                Json::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()),
                _ => None,
            }
        };
        if get(&j, "ccl_delta").is_none() {
            return Err("not a delta (no ccl_delta)".into());
        }
        let arr = |v: Option<Json>| match v {
            Some(Json::Arr(a)) => a,
            _ => Vec::new(),
        };
        let values = |v: Option<Json>| -> Vec<FieldValue> {
            arr(v)
                .iter()
                .map(|x| {
                    if let Json::Str(s) = x {
                        params::decode(s)
                    } else {
                        FieldValue::Null
                    }
                })
                .collect()
        };
        let key = |v: Option<Json>| match v {
            Some(Json::Int(i)) => Some(i),
            _ => None,
        };
        let mut d = Delta::default();
        for f in arr(get(&j, "fields")) {
            let name = match get(&f, "name") {
                Some(Json::Str(s)) => s,
                _ => return Err("delta: a field has no name".into()),
            };
            let kind = match get(&f, "kind") {
                Some(Json::Str(s)) => kind_of(&s),
                _ => FieldKind::Text,
            };
            d.fields.push(Field::new(name, kind));
        }
        for r in arr(get(&j, "records")) {
            let status = match get(&r, "status") {
                Some(Json::Str(s)) => status_of(&s)?,
                _ => UpdateStatus::Unmodified,
            };
            let old = get(&r, "old").map(|o| values(Some(o)));
            d.records.push(DeltaRecord {
                status,
                key: key(get(&r, "key")),
                values: values(get(&r, "values")),
                old,
            });
        }
        for r in arr(get(&j, "deleted")) {
            d.deleted.push(Row {
                key: key(get(&r, "key")),
                values: values(get(&r, "values")),
            });
        }
        Ok(d)
    }

    // ---- XML ------------------------------------------------------------------

    /// As XML: `<delta><field name kind/>...<record status key><v>..</v>
    /// <old><v>..</v></old></record>...<deleted key>...</deleted></delta>`.
    pub fn to_xml(&self) -> String {
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        let vals = |v: &[FieldValue]| {
            v.iter()
                .map(|x| format!("<v>{}</v>", esc(&params::encode(x))))
                .collect::<String>()
        };
        let key = |k: Option<i64>| k.map_or(String::new(), |k| format!(" key=\"{k}\""));
        let mut out =
            String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<delta version=\"1\">\n");
        for f in &self.fields {
            out.push_str(&format!(
                "  <field name=\"{}\" kind=\"{}\"/>\n",
                esc(&f.name),
                kind_name(f.kind)
            ));
        }
        for r in &self.records {
            out.push_str(&format!(
                "  <record status=\"{}\"{}>{}",
                r.status.ident(),
                key(r.key),
                vals(&r.values)
            ));
            if let Some(old) = &r.old {
                out.push_str(&format!("<old>{}</old>", vals(old)));
            }
            out.push_str("</record>\n");
        }
        for r in &self.deleted {
            out.push_str(&format!(
                "  <deleted{}>{}</deleted>\n",
                key(r.key),
                vals(&r.values)
            ));
        }
        out.push_str("</delta>\n");
        out
    }

    /// Reads what [`Delta::to_xml`] writes.
    pub fn from_xml(text: &str) -> Result<Delta, String> {
        let unesc = |s: &str| {
            s.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&amp;", "&")
        };
        let attr = |tag: &str, name: &str| -> Option<String> {
            let pat = format!(" {name}=\"");
            let at = tag.find(&pat)? + pat.len();
            let end = tag[at..].find('"')? + at;
            Some(unesc(&tag[at..end]))
        };
        let values = |body: &str| -> Vec<FieldValue> {
            body.split("<v>")
                .skip(1)
                .map(|p| params::decode(&unesc(p.split("</v>").next().unwrap_or_default())))
                .collect()
        };
        if !text.contains("<delta") {
            return Err("not a delta (no <delta>)".into());
        }
        let mut d = Delta::default();
        let mut rest = text;
        while let Some(at) = rest.find('<') {
            rest = &rest[at..];
            let tag_end = rest.find('>').ok_or("delta: a tag does not close")?;
            let tag = &rest[..tag_end + 1];
            let name: String = tag[1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '?' || *c == '/')
                .collect();
            match name.as_str() {
                "field" => {
                    d.fields.push(Field::new(
                        attr(tag, "name").ok_or("delta: a field has no name")?,
                        kind_of(&attr(tag, "kind").unwrap_or_default()),
                    ));
                    rest = &rest[tag_end + 1..];
                }
                "record" | "deleted" => {
                    let close = format!("</{name}>");
                    let end = rest
                        .find(&close)
                        .ok_or_else(|| format!("delta: <{name}> does not close"))?;
                    let body = &rest[tag_end + 1..end];
                    let key = attr(tag, "key").and_then(|k| k.parse().ok());
                    if name == "record" {
                        let (now, old) = match body.split_once("<old>") {
                            Some((a, b)) => (
                                a,
                                Some(values(b.split("</old>").next().unwrap_or_default())),
                            ),
                            None => (body, None),
                        };
                        d.records.push(DeltaRecord {
                            status: status_of(
                                &attr(tag, "status").unwrap_or_else(|| "usUnmodified".into()),
                            )?,
                            key,
                            values: values(now),
                            old,
                        });
                    } else {
                        d.deleted.push(Row {
                            key,
                            values: values(body),
                        });
                    }
                    rest = &rest[end + close.len()..];
                }
                _ => rest = &rest[tag_end + 1..],
            }
        }
        Ok(d)
    }

    // ---- binary ---------------------------------------------------------------

    /// CCL's binary form: lines of typed values, each length-prefixed.
    pub fn to_binary(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        let mut put = |s: &str| {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        };
        put(&self.fields.len().to_string());
        for f in &self.fields {
            put(&f.name);
            put(kind_name(f.kind));
        }
        put(&self.records.len().to_string());
        for r in &self.records {
            put(r.status.ident());
            put(&r.key.map_or(String::new(), |k| k.to_string()));
            put(if r.old.is_some() { "1" } else { "0" });
            for v in r.values.iter().chain(r.old.iter().flatten()) {
                put(&params::encode(v));
            }
        }
        put(&self.deleted.len().to_string());
        for r in &self.deleted {
            put(&r.key.map_or(String::new(), |k| k.to_string()));
            for v in &r.values {
                put(&params::encode(v));
            }
        }
        out
    }

    pub fn from_binary(data: &[u8]) -> Result<Delta, String> {
        let mut body = data.strip_prefix(MAGIC).ok_or("not a delta file")?;
        let mut next = || -> Result<String, String> {
            let n = u32::from_le_bytes(
                body.get(..4)
                    .ok_or("delta: cut short")?
                    .try_into()
                    .map_err(|_| "delta: cut short")?,
            ) as usize;
            let s = String::from_utf8(body.get(4..4 + n).ok_or("delta: cut short")?.to_vec())
                .map_err(|e| e.to_string())?;
            body = &body[4 + n..];
            Ok(s)
        };
        let count = |s: String| {
            s.parse::<usize>()
                .map_err(|_| "delta: bad count".to_string())
        };
        let mut d = Delta::default();
        for _ in 0..count(next()?)? {
            let name = next()?;
            d.fields.push(Field::new(name, kind_of(&next()?)));
        }
        let width = d.fields.len();
        for _ in 0..count(next()?)? {
            let status = status_of(&next()?)?;
            let key = next()?.parse().ok();
            let has_old = next()? == "1";
            let values = (0..width)
                .map(|_| next().map(|s| params::decode(&s)))
                .collect::<Result<Vec<_>, _>>()?;
            let old = if has_old {
                Some(
                    (0..width)
                        .map(|_| next().map(|s| params::decode(&s)))
                        .collect::<Result<Vec<_>, _>>()?,
                )
            } else {
                None
            };
            d.records.push(DeltaRecord {
                status,
                key,
                values,
                old,
            });
        }
        for _ in 0..count(next()?)? {
            let key = next()?.parse().ok();
            let values = (0..width)
                .map(|_| next().map(|s| params::decode(&s)))
                .collect::<Result<Vec<_>, _>>()?;
            d.deleted.push(Row { key, values });
        }
        Ok(d)
    }

    /// In `format`.
    pub fn to_bytes(&self, format: DeltaFormat) -> Vec<u8> {
        match format {
            DeltaFormat::Json => self.to_json().into_bytes(),
            DeltaFormat::Xml => self.to_xml().into_bytes(),
            DeltaFormat::Binary => self.to_binary(),
        }
    }

    /// Any of the three forms (told apart by content).
    pub fn from_bytes(data: &[u8]) -> Result<Delta, String> {
        if data.starts_with(MAGIC) {
            return Delta::from_binary(data);
        }
        let text = std::str::from_utf8(data).map_err(|e| format!("delta: {e}"))?;
        if text.trim_start().starts_with('<') {
            Delta::from_xml(text)
        } else {
            Delta::from_json(text)
        }
    }
}

// ---- the dataset components -----------------------------------------------------

/// Saves dataset `id`'s records and cached changes to `w` in `format`.
pub fn save_delta_to_stream(
    app: &App,
    id: ComponentId,
    w: &mut dyn Write,
    format: DeltaFormat,
) -> Result<(), String> {
    let core = super::data_set(app, id).ok_or("not a dataset")?;
    w.write_all(&core.delta().to_bytes(format))
        .map_err(|e| e.to_string())
}

/// Saves them to `path` (`.json`, `.xml`, else binary).
pub fn save_delta_to_file(app: &App, id: ComponentId, path: &str) -> Result<(), String> {
    let core = super::data_set(app, id).ok_or("not a dataset")?;
    std::fs::write(path, core.delta().to_bytes(DeltaFormat::of_path(path)))
        .map_err(|e| format!("{path}: {e}"))
}

/// Loads records and changes saved before into dataset `id` (open).
pub fn load_delta_from_stream(
    app: &mut App,
    id: ComponentId,
    r: &mut dyn Read,
) -> Result<(), String> {
    let mut data = Vec::new();
    r.read_to_end(&mut data).map_err(|e| e.to_string())?;
    let delta = Delta::from_bytes(&data)?;
    with_data_set(app, id, |app, ds| {
        ds.core_mut().load_delta(&delta)?;
        super::settle(app, ds);
        Ok(())
    })
}

/// [`load_delta_from_stream`] from `path`.
pub fn load_delta_from_file(app: &mut App, id: ComponentId, path: &str) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    load_delta_from_stream(app, id, &mut data.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Delta {
        Delta {
            fields: vec![
                Field::new("id", FieldKind::Integer),
                Field::new("name", FieldKind::Text),
                Field::new("pic", FieldKind::Blob),
            ],
            records: vec![
                DeltaRecord {
                    status: UpdateStatus::Unmodified,
                    key: Some(1),
                    values: vec![1.into(), "Ada <&\"> ok".into(), FieldValue::Null],
                    old: None,
                },
                DeltaRecord {
                    status: UpdateStatus::Modified,
                    key: Some(2),
                    values: vec![2.into(), "Grace".into(), FieldValue::Blob(vec![0, 255])],
                    old: Some(vec![2.into(), "grace".into(), FieldValue::Null]),
                },
                DeltaRecord {
                    status: UpdateStatus::Inserted,
                    key: None,
                    values: vec![FieldValue::Null, "new\nline".into(), FieldValue::Null],
                    old: None,
                },
            ],
            deleted: vec![Row {
                key: Some(3),
                values: vec![3.into(), "gone".into(), FieldValue::Null],
            }],
        }
    }

    #[test]
    fn deltas_round_trip_in_every_form() {
        let d = sample();
        assert_eq!(Delta::from_json(&d.to_json()).unwrap(), d);
        assert_eq!(Delta::from_xml(&d.to_xml()).unwrap(), d);
        assert_eq!(Delta::from_binary(&d.to_binary()).unwrap(), d);
        for f in [DeltaFormat::Json, DeltaFormat::Xml, DeltaFormat::Binary] {
            assert_eq!(Delta::from_bytes(&d.to_bytes(f)).unwrap(), d, "{f:?}");
        }
        assert_eq!(DeltaFormat::of_path("a/b.XML"), DeltaFormat::Xml);
        assert_eq!(DeltaFormat::of_path("b.delta"), DeltaFormat::Binary);
        assert!(Delta::from_bytes(b"{\"rows\":[]}").is_err());
    }
}
