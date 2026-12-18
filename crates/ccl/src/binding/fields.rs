//! Dataset fields as binding sources (features `binding` + `db`):
//! `Binding.Source` (or `ListBinding.Source`) may be a `DataSource` or a
//! dataset, and the path a field name.  The value is the current record's
//! (the edit buffer while editing); writes go through the dataset's own
//! rules: `Edit` is started (when the data source's `AutoEdit` allows),
//! read-only datasets and fields refuse, the field's range and
//! `OnFieldValidate` check, `OnFieldSetText` parses text.

use crate::app::App;
use crate::component::ComponentId;
use crate::db::{self, DataSetState, FieldKind, FieldValue};
use crate::reflect::{PropKind, Value};

/// The dataset behind binding source `src`: a `DataSource`'s (when
/// enabled), or `src` itself when it is a dataset.
pub fn data_set_of(app: &App, src: ComponentId) -> Option<ComponentId> {
    if app.get::<db::DataSource>(src).is_some() {
        return db::source_data_set(app, src);
    }
    app.get_dyn(src)?.as_data_set().map(|_| src)
}

/// Whether `src` is a `DataSource` or a dataset.
pub fn is_data_source(app: &App, src: ComponentId) -> bool {
    app.get::<db::DataSource>(src).is_some()
        || app.get_dyn(src).is_some_and(|c| c.as_data_set().is_some())
}

/// A field value as a property value (`NULL`: `Nil`; a blob: a picture
/// when it decodes as one, else its bytes' length as text).
pub fn to_value(v: &FieldValue) -> Value {
    match v {
        FieldValue::Null => Value::Nil,
        FieldValue::Integer(i) => Value::Int(*i),
        FieldValue::Float(f) => Value::Float(*f),
        FieldValue::Text(s) => Value::Str(s.clone()),
        FieldValue::Boolean(b) => Value::Bool(*b),
        FieldValue::Blob(b) if b.is_empty() => Value::Picture(None),
        FieldValue::Blob(b) => match crate::picture::decode(b)
            .ok()
            .or_else(|| crate::graphics::Image::from_data(b))
        {
            Some(img) => Value::Picture(Some(img)),
            None => Value::Str(v.display()),
        },
        // As text: every digit and the zone, and parsed back when edited.
        #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
        other => Value::Str(other.display()),
    }
}

/// The property kind a field's values convert to.
pub fn kind_of(kind: FieldKind) -> PropKind {
    match kind {
        FieldKind::Integer => PropKind::Int,
        FieldKind::Float => PropKind::Float,
        FieldKind::Text => PropKind::Str,
        FieldKind::Boolean => PropKind::Bool,
        FieldKind::Blob => PropKind::Picture,
        #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
        _ => PropKind::Str,
    }
}

/// A property value as a value of a field of `kind`; `Err` says why it
/// cannot be one.
pub fn to_field(v: &Value, kind: FieldKind) -> Result<FieldValue, String> {
    Ok(match (v, kind) {
        (Value::Nil, _) => FieldValue::Null,
        (Value::Picture(None), FieldKind::Blob) => FieldValue::Null,
        (Value::Picture(Some(img)), FieldKind::Blob) => FieldValue::Blob(
            crate::picture::encode(img, crate::picture::ImageFormat::Png)
                .unwrap_or_else(|_| img.to_data()),
        ),
        (Value::Color(c), FieldKind::Integer) => FieldValue::Integer(super::convert::color_int(*c)),
        (Value::Color(c), FieldKind::Text) => FieldValue::Text(c.to_rfm()),
        (Value::Int(i), FieldKind::Integer) => FieldValue::Integer(*i),
        (Value::Int(i), FieldKind::Float) => FieldValue::Float(*i as f64),
        (Value::Float(f), FieldKind::Float) => FieldValue::Float(*f),
        (Value::Float(f), FieldKind::Integer) => FieldValue::Integer(f.round() as i64),
        (Value::Bool(b), FieldKind::Boolean) => FieldValue::Boolean(*b),
        (Value::Bool(b), FieldKind::Integer) => FieldValue::Integer(i64::from(*b)),
        (_, FieldKind::Blob) => return Err("a binary field takes a picture".into()),
        (v, k) => FieldValue::parse(k, &v.to_text())?,
    })
}

/// Field `field` of `ds`'s current record: `None` when the dataset is
/// closed, has no current record, or no such field.
pub fn current(app: &App, ds: ComponentId, field: &str) -> Option<Value> {
    let core = db::data_set(app, ds)?;
    if !core.active() {
        return None;
    }
    core.field_by_name(field).map(to_value)
}

/// The kind of field `field` of `ds` (open or not).
pub fn field_kind(app: &App, ds: ComponentId, field: &str) -> Option<FieldKind> {
    let core = db::data_set(app, ds)?;
    if core.active() {
        return core
            .fields()
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(field))
            .map(|f| f.kind);
    }
    None
}

/// Field `field` of the current record as shown: its `DisplayFormat`,
/// then `OnFieldGetText`; `None` as for [`current`].
pub fn display(app: &mut App, ds: ComponentId, field: &str) -> Option<String> {
    current(app, ds, field)?;
    Some(db::display_text(app, ds, field))
}

/// What a binding's source stamp is made of for a dataset: its version,
/// state and whether it is open.
pub fn stamp(app: &App, ds: Option<ComponentId>) -> u64 {
    let Some(core) = ds.and_then(|d| db::data_set(app, d)) else {
        return 0;
    };
    let state = match core.state() {
        DataSetState::Inactive => 0,
        DataSetState::Browse => 1,
        DataSetState::Edit => 2,
        DataSetState::Insert => 3,
    };
    core.version()
        .wrapping_mul(8)
        .wrapping_add(state)
        .wrapping_add(u64::from(core.active()) << 62)
}

/// Writes `value` to field `field` of `ds`'s current record (through
/// `source`'s `AutoEdit`, when it is a `DataSource`), and posts the record
/// when `post`.
pub fn write(
    app: &mut App,
    source: ComponentId,
    ds: ComponentId,
    field: &str,
    value: &Value,
    post: bool,
) -> Result<(), String> {
    let core = db::data_set(app, ds).ok_or("the data source has no dataset")?;
    if !core.active() {
        return Err("the dataset is not open".into());
    }
    if !core.can_modify() {
        return Err("the dataset is read-only".into());
    }
    let auto_edit = app
        .get::<db::DataSource>(source)
        .is_none_or(|s| s.auto_edit);
    if !auto_edit && !core.modified() {
        return Err("the dataset is not being edited".into());
    }
    let kind = core
        .fields()
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(field))
        .map(|f| f.kind)
        .ok_or_else(|| format!("no field {field}"))?;
    // Text goes through the field's own parsing (`OnFieldSetText`,
    // `DisplayValues`); the rest converts.
    match value {
        Value::Str(s) if kind != FieldKind::Blob => db::set_text(app, ds, field, s)?,
        v => db::set_value(app, ds, field, to_field(v, kind)?)?,
    }
    if post && db::data_set(app, ds).is_some_and(|c| c.modified()) {
        db::apply(app, ds, db::DataOp::Post)?;
    }
    Ok(())
}

/// Whether writing field `field` of `ds` can work at all (open, writable
/// dataset, field not read-only or calculated): a binding that cannot
/// write shows the record's value again instead of keeping the edit.
pub fn writable(app: &App, ds: ComponentId, field: &str) -> bool {
    let Some(c) = app.get_dyn(ds).and_then(|c| c.as_data_set()) else {
        return false;
    };
    let core = c.core();
    if !core.can_modify() {
        return false;
    }
    let Some(i) = core.field_index(field) else {
        return false;
    };
    i < core.stored_field_count()
        && !c
            .persistent_fields()
            .iter()
            .any(|p| p.field_name.eq_ignore_ascii_case(field) && p.read_only)
}

/// The field names of `src`'s dataset (open, or read once from storage):
/// what a designer offers for `SourcePath`.
pub fn field_names(app: &App, src: ComponentId) -> Vec<String> {
    if app.get::<db::DataSource>(src).is_some() {
        return db::schema(app, src);
    }
    db::data_set_fields(app, src)
        .map(|f| f.into_iter().map(|f| f.name).collect())
        .unwrap_or_default()
}
