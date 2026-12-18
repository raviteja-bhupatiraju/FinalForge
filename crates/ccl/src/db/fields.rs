//! Persistent fields and grid columns, Delphi style.
//!
//! A dataset's `Fields` (the Fields Editor's list) say which of its
//! fields a `DBGrid` shows by default, in what order and how: caption
//! (`DisplayLabel`), width in characters (`DisplayWidth`), `Alignment`,
//! `DisplayFormat` (`#,##0.00`; `Yes;No` for a Boolean field), and
//! whether the field can be changed (`ReadOnly`) or is shown at all
//! (`Visible`).  An empty list is every field, as stored.
//!
//! A persistent field can also be calculated (`FieldKind = fkCalculated`,
//! its values set in the dataset's `OnCalcFields`) or looked up in
//! another dataset (`fkLookup`), and it checks what is posted:
//! `Required`, `MinValue`/`MaxValue`, `CustomConstraint`.  Its
//! `ProviderFlags` say how it takes part in writing records back
//! (`pfInKey`: part of the primary key).
//!
//! A `DBGrid`'s `Columns` (the Columns Editor's list) override that for
//! the grid: each column names its field and has its own `Title`,
//! `Width` in pixels, `Alignment`, `Visible` and `ReadOnly`.

use std::ops::{Deref, DerefMut};

use super::{Field, FieldKind, FieldValue};
use crate::collection::{Collection, CollectionItem};
use crate::reflect::{PropError, PropInfo, Reflect, Value};
use crate::types::{Alignment, Color};

/// Properties of `T` that are streamed only when they differ from
/// `T::default()`: an item's newer properties do not clutter the `.rfm`
/// of items that do not use them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sparse<T>(pub T);

impl<T> Deref for Sparse<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Sparse<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T: Reflect + Default> Reflect for Sparse<T> {
    fn props(&self, out: &mut Vec<PropInfo>) {
        let mut mine = Vec::new();
        self.0.props(&mut mine);
        let default = T::default();
        for mut p in mine {
            p.stored = p.stored && self.0.get_prop(p.name) != default.get_prop(p.name);
            out.push(p);
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        self.0.get_prop(name)
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        self.0.set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.0.enum_values(name)
    }
}

crate::ccl_enum! {
    /// `TFieldKind`: where a field's values come from.
    pub enum FieldOrigin {
        Data => "fkData",
        Calculated => "fkCalculated",
        Lookup => "fkLookup",
    }
}

crate::ccl_enum! {
    /// `TProviderFlag`: how a field takes part in writing records back.
    pub enum ProviderFlag {
        /// Written by `UPDATE` and `INSERT`.
        InUpdate => "pfInUpdate",
        /// Compared in the `WHERE` of an update.
        InWhere => "pfInWhere",
        /// Part of the primary key (the record's identity).
        InKey => "pfInKey",
        /// Not shown to a client.
        Hidden => "pfHidden",
    }
}
/// `TProviderFlags` (Delphi's default: `[pfInUpdate, pfInWhere]`).
pub type ProviderFlags = crate::types::EnumSet<ProviderFlag>;

/// The `ProviderFlags` a field has unless told otherwise.
pub fn default_provider_flags() -> ProviderFlags {
    ProviderFlags::of(&[ProviderFlag::InUpdate, ProviderFlag::InWhere])
}

crate::ccl_enum! {
    /// `TFieldType`: a field's declared type (a calculated or lookup
    /// field's, a `MemDataSet` field definition's, a parameter's).
    pub enum FieldType {
        Unknown => "ftUnknown",
        String => "ftString",
        WideString => "ftWideString",
        Memo => "ftMemo",
        Integer => "ftInteger",
        Smallint => "ftSmallint",
        Largeint => "ftLargeint",
        AutoInc => "ftAutoInc",
        Float => "ftFloat",
        Currency => "ftCurrency",
        Boolean => "ftBoolean",
        Blob => "ftBlob",
        Date => "ftDate",
        Time => "ftTime",
        DateTime => "ftDateTime",
        /// A binary-coded decimal (`NUMERIC`); a float without `db-decimal`.
        Bcd => "ftBCD",
        /// FireDAC's `ftFMTBcd`: a decimal of up to 38 digits.
        FmtBcd => "ftFMTBcd",
        /// A GUID; text without `db-datetime`.
        Guid => "ftGuid",
        /// A moment with its time zone (`timestamptz`); text without
        /// `db-datetime`.
        TimeStampOffset => "ftTimeStampOffset",
    }
}

impl FieldType {
    /// The storage type of a field of this type (dates are text, decimals
    /// floats, unless `db-datetime` and `db-decimal` are on).
    pub fn kind(self) -> FieldKind {
        match self {
            FieldType::Integer | FieldType::Smallint | FieldType::Largeint | FieldType::AutoInc => {
                FieldKind::Integer
            }
            FieldType::Float => FieldKind::Float,
            #[cfg(feature = "db-decimal")]
            FieldType::Currency => FieldKind::Currency,
            #[cfg(feature = "db-decimal")]
            FieldType::Bcd | FieldType::FmtBcd => FieldKind::Decimal,
            #[cfg(not(feature = "db-decimal"))]
            FieldType::Currency | FieldType::Bcd | FieldType::FmtBcd => FieldKind::Float,
            FieldType::Boolean => FieldKind::Boolean,
            FieldType::Blob => FieldKind::Blob,
            #[cfg(feature = "db-datetime")]
            FieldType::Date => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            FieldType::Time => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            FieldType::DateTime => FieldKind::DateTime,
            #[cfg(feature = "db-datetime")]
            FieldType::TimeStampOffset => FieldKind::Timestamp,
            #[cfg(feature = "db-datetime")]
            FieldType::Guid => FieldKind::Guid,
            _ => FieldKind::Text,
        }
    }
    /// The type that stores `kind`.
    pub fn of_kind(kind: FieldKind) -> FieldType {
        match kind {
            FieldKind::Integer => FieldType::Integer,
            FieldKind::Float => FieldType::Float,
            FieldKind::Boolean => FieldType::Boolean,
            FieldKind::Blob => FieldType::Blob,
            FieldKind::Text => FieldType::String,
            #[cfg(feature = "db-decimal")]
            FieldKind::Decimal => FieldType::FmtBcd,
            #[cfg(feature = "db-decimal")]
            FieldKind::Currency => FieldType::Currency,
            #[cfg(feature = "db-datetime")]
            FieldKind::Date => FieldType::Date,
            #[cfg(feature = "db-datetime")]
            FieldKind::Time => FieldType::Time,
            #[cfg(feature = "db-datetime")]
            FieldKind::DateTime => FieldType::DateTime,
            #[cfg(feature = "db-datetime")]
            FieldKind::Timestamp => FieldType::TimeStampOffset,
            #[cfg(feature = "db-datetime")]
            FieldKind::Guid => FieldType::Guid,
        }
    }
}

/// A persistent field's other properties (streamed when set).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldExtras {
    /// `FieldKind`: stored, calculated (`OnCalcFields`) or looked up.
    pub field_kind: FieldOrigin,
    /// `DataType` of a calculated or lookup field.
    pub data_type: FieldType,
    /// `LookupDataSet` (its name, on the same form or data module),
    /// `KeyFields` (this dataset's), `LookupKeyFields` and
    /// `LookupResultField` (the lookup dataset's): a lookup field.
    pub lookup_data_set: String,
    pub key_fields: String,
    pub lookup_key_fields: String,
    pub lookup_result_field: String,
    /// `Required`: a record without a value is not posted.
    pub required: bool,
    /// `EditMask` (kept for the edit controls; not enforced here).
    pub edit_mask: String,
    /// `DefaultExpression`: a new record's value (a literal: `0`, `'NO'`).
    pub default_expression: String,
    /// `MinValue` / `MaxValue` of a number (both 0: no check).
    pub min_value: f64,
    pub max_value: f64,
    /// `DisplayValues` of a Boolean (`Yes;No`), shown and typed.
    pub display_values: String,
    /// `EditFormat`: a number as an editor shows it (`0.00`).
    pub edit_format: String,
    /// `CustomConstraint` (a filter expression a posted record must pass)
    /// and its `ConstraintErrorMessage`.
    pub custom_constraint: String,
    pub constraint_error_message: String,
    /// `ProviderFlags` (`pfInKey`: a primary key column).
    pub provider_flags: ProviderFlags,
}

impl Default for FieldExtras {
    fn default() -> Self {
        FieldExtras {
            field_kind: FieldOrigin::Data,
            data_type: FieldType::Unknown,
            lookup_data_set: String::new(),
            key_fields: String::new(),
            lookup_key_fields: String::new(),
            lookup_result_field: String::new(),
            required: false,
            edit_mask: String::new(),
            default_expression: String::new(),
            min_value: 0.0,
            max_value: 0.0,
            display_values: String::new(),
            edit_format: String::new(),
            custom_constraint: String::new(),
            constraint_error_message: String::new(),
            provider_flags: default_provider_flags(),
        }
    }
}

crate::published! {
    impl FieldExtras {
        FieldKind: Ident (field_kind);
        DataType: Ident (data_type);
        LookupDataSet: Str (lookup_data_set);
        KeyFields: Str (key_fields);
        LookupKeyFields: Str (lookup_key_fields);
        LookupResultField: Str (lookup_result_field);
        Required: Bool (required);
        EditMask: Str (edit_mask);
        DefaultExpression: Str (default_expression);
        MinValue: Float (min_value);
        MaxValue: Float (max_value);
        DisplayValues: Str (display_values);
        EditFormat: Str (edit_format);
        CustomConstraint: Str (custom_constraint);
        ConstraintErrorMessage: Str (constraint_error_message);
        ProviderFlags: Set (provider_flags);
    }
}

/// `TField` as the Fields Editor makes it: how one field is shown, and
/// for a calculated or lookup field, where its values come from.
#[derive(Clone, Debug, PartialEq)]
pub struct PersistentField {
    pub field_name: String,
    /// The caption (`FieldName` when empty).
    pub display_label: String,
    /// In characters; 0 sizes the column to the values.
    pub display_width: i32,
    pub visible: bool,
    pub alignment: Alignment,
    pub read_only: bool,
    /// `FormatFloat` pattern of a number (`#,##0.00`), or `True;False`
    /// texts of a Boolean.
    pub display_format: String,
    /// The other properties: kind, lookup, checks, edit format.
    pub ext: Sparse<FieldExtras>,
}

impl Eq for PersistentField {}

impl std::hash::Hash for PersistentField {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (
            &self.field_name,
            &self.display_label,
            self.display_width,
            self.visible,
            self.alignment,
            self.read_only,
            &self.display_format,
        )
            .hash(h);
        let e = &self.ext;
        (
            e.field_kind,
            e.data_type,
            &e.lookup_data_set,
            &e.key_fields,
            &e.lookup_key_fields,
            &e.lookup_result_field,
            e.required,
        )
            .hash(h);
        (
            &e.default_expression,
            e.min_value.to_bits(),
            e.max_value.to_bits(),
            &e.display_values,
            &e.edit_format,
            &e.custom_constraint,
            e.provider_flags,
        )
            .hash(h);
    }
}

impl Default for PersistentField {
    fn default() -> Self {
        PersistentField {
            field_name: String::new(),
            display_label: String::new(),
            display_width: 0,
            visible: true,
            alignment: Alignment::LeftJustify,
            read_only: false,
            display_format: String::new(),
            ext: Sparse::default(),
        }
    }
}

impl PersistentField {
    /// The persistent field for `field`, numbers right-aligned as in
    /// Delphi.
    pub fn for_field(field: &Field) -> Self {
        let numeric = field.kind.is_numeric();
        PersistentField {
            field_name: field.name.clone(),
            alignment: if numeric {
                Alignment::RightJustify
            } else {
                Alignment::LeftJustify
            },
            ..Default::default()
        }
    }
    /// A calculated field `name` of type `data_type`.
    pub fn calculated(name: &str, data_type: FieldType) -> Self {
        let mut f = PersistentField {
            field_name: name.into(),
            ..Default::default()
        };
        f.ext.field_kind = FieldOrigin::Calculated;
        f.ext.data_type = data_type;
        f
    }
    /// A lookup field `name`: `key_fields` of this dataset matched with
    /// `lookup_key_fields` of `lookup_data_set`, showing its `result`.
    pub fn lookup(
        name: &str,
        lookup_data_set: &str,
        key_fields: &str,
        lookup_key_fields: &str,
        result: &str,
    ) -> Self {
        let mut f = PersistentField {
            field_name: name.into(),
            ..Default::default()
        };
        f.ext.field_kind = FieldOrigin::Lookup;
        f.ext.lookup_data_set = lookup_data_set.into();
        f.ext.key_fields = key_fields.into();
        f.ext.lookup_key_fields = lookup_key_fields.into();
        f.ext.lookup_result_field = result.into();
        f
    }
    /// `DisplayName`: the label, or the field's name.
    pub fn caption(&self) -> &str {
        if self.display_label.is_empty() {
            &self.field_name
        } else {
            &self.display_label
        }
    }
    /// Whether it is part of the primary key (`pfInKey`).
    pub fn in_key(&self) -> bool {
        self.ext.provider_flags.contains(ProviderFlag::InKey)
    }
    /// Whether it is calculated or looked up (not stored).
    pub fn is_virtual(&self) -> bool {
        self.ext.field_kind != FieldOrigin::Data
    }
    /// The field a calculated or lookup field adds to the dataset.
    pub fn virtual_field(&self) -> Field {
        let kind = if self.ext.data_type == FieldType::Unknown {
            FieldKind::Text
        } else {
            self.ext.data_type.kind()
        };
        Field::new(self.field_name.clone(), kind)
    }
    /// `value` as this field shows it.
    pub fn display(&self, value: &FieldValue) -> String {
        if !self.ext.display_values.is_empty() && matches!(value, FieldValue::Boolean(_)) {
            return display_text(value, &self.ext.display_values);
        }
        display_text(value, &self.display_format)
    }
    /// `value` as an editor shows it (`EditFormat`, else as stored).
    pub fn edit_text(&self, value: &FieldValue) -> String {
        if self.ext.edit_format.is_empty() || !is_number(value) {
            return value.display();
        }
        display_text(value, &self.ext.edit_format)
    }
    /// `text` as typed into a field of type `kind`: a Boolean takes its
    /// `DisplayValues` (or `DisplayFormat`) texts too.
    pub fn parse(&self, kind: FieldKind, text: &str) -> Result<FieldValue, String> {
        if kind == FieldKind::Boolean {
            let texts = if self.ext.display_values.is_empty() {
                &self.display_format
            } else {
                &self.ext.display_values
            };
            if let Some((t, f)) = texts.split_once(';') {
                let typed = text.trim();
                if !t.trim().is_empty() && typed.eq_ignore_ascii_case(t.trim()) {
                    return Ok(FieldValue::Boolean(true));
                }
                if !f.trim().is_empty() && typed.eq_ignore_ascii_case(f.trim()) {
                    return Ok(FieldValue::Boolean(false));
                }
            }
        }
        FieldValue::parse(kind, text)
    }
    /// Whether `value` is in `MinValue..MaxValue` (when they are set).
    pub fn check_range(&self, value: &FieldValue) -> Result<(), String> {
        let (min, max) = (self.ext.min_value, self.ext.max_value);
        if min == 0.0 && max == 0.0 {
            return Ok(());
        }
        let v = match value {
            FieldValue::Integer(i) => *i as f64,
            FieldValue::Float(f) => *f,
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(d) => d.to_f64(),
            _ => return Ok(()),
        };
        if v < min || v > max {
            return Err(format!(
                "{} is not a valid value for field '{}'. The allowed range is {min} to {max}",
                value.display(),
                self.caption()
            ));
        }
        Ok(())
    }
    /// The `DefaultExpression` as a value of type `kind` (`NULL` when
    /// there is none).
    pub fn default_value(&self, kind: FieldKind) -> FieldValue {
        let e = self.ext.default_expression.trim();
        if e.is_empty() {
            return FieldValue::Null;
        }
        let e = e
            .strip_prefix('\'')
            .and_then(|x| x.strip_suffix('\''))
            .map_or_else(|| e.to_string(), |x| x.replace("''", "'"));
        FieldValue::parse(kind, &e).unwrap_or(FieldValue::Text(e))
    }
}

impl CollectionItem for PersistentField {
    fn display_name(&self) -> String {
        if self.field_name.is_empty() {
            "Field".into()
        } else {
            self.field_name.clone()
        }
    }
}

crate::published! {
    impl PersistentField {
        @base ext;
        FieldName: Str (field_name);
        DisplayLabel: Str (display_label);
        DisplayWidth: Int (display_width);
        Visible: Bool (visible);
        Alignment: Ident (alignment);
        ReadOnly: Bool (read_only);
        DisplayFormat: Str (display_format);
    }
}

crate::ccl_enum! {
    /// `TColumnButtonStyle`: what a column's cell editor offers.
    pub enum ColumnButtonStyle {
        Auto => "cbsAuto",
        Ellipsis => "cbsEllipsis",
        None => "cbsNone",
    }
}

/// A column's other properties (streamed when set).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ColumnExtras {
    /// `Color` of the cells (`clDefault`: the grid's).
    pub color: Color,
    /// `ButtonStyle`: `cbsEllipsis` fires `OnEditButtonClick` (F2 or a
    /// double click on the cell); a `PickList` makes it a choice.
    pub button_style: ColumnButtonStyle,
    /// `PickList`: the values the cell offers (Ctrl+Down cycles them).
    pub pick_list: Vec<String>,
    /// `Title.Alignment`.
    pub title_alignment: Alignment,
}

impl Default for ColumnExtras {
    fn default() -> Self {
        ColumnExtras {
            color: Color::DEFAULT,
            button_style: ColumnButtonStyle::Auto,
            pick_list: Vec::new(),
            title_alignment: Alignment::LeftJustify,
        }
    }
}

crate::published! {
    impl ColumnExtras {
        Color: Color (color);
        ButtonStyle: Ident (button_style);
        PickList: Strings { get(s) s.pick_list.clone(); set(s, v) s.pick_list = v; }
        TitleAlignment: Ident (title_alignment);
    }
}

/// `TColumn`: a `DBGrid` column.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Column {
    pub field_name: String,
    /// `Title.Caption` (the field's caption when empty).
    pub title: String,
    /// In pixels; 0 sizes it to the values.
    pub width: i32,
    pub alignment: Alignment,
    pub visible: bool,
    pub read_only: bool,
    /// The other properties: color, button style, pick list.
    pub ext: Sparse<ColumnExtras>,
}

impl std::hash::Hash for Sparse<ColumnExtras> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.hash(h);
    }
}

impl Eq for Sparse<ColumnExtras> {}

impl Default for Column {
    fn default() -> Self {
        Column {
            field_name: String::new(),
            title: String::new(),
            width: 0,
            alignment: Alignment::LeftJustify,
            visible: true,
            read_only: false,
            ext: Sparse::default(),
        }
    }
}

impl CollectionItem for Column {
    fn display_name(&self) -> String {
        if !self.title.is_empty() {
            self.title.clone()
        } else if self.field_name.is_empty() {
            "Column".into()
        } else {
            self.field_name.clone()
        }
    }
}

crate::published! {
    impl Column {
        @base ext;
        FieldName: Str (field_name);
        Title: Str (title);
        Width: Int (width);
        Alignment: Ident (alignment);
        Visible: Bool (visible);
        ReadOnly: Bool (read_only);
    }
}

/// The persistent fields of a dataset component (`Fields`).
pub trait DataSetFields {
    fn persistent_fields(&self) -> &Collection<PersistentField>;
}

/// `value` shown with `format` (a `FormatFloat` pattern for a number,
/// `True;False` texts for a Boolean; empty: as stored).
pub fn display_text(value: &FieldValue, format: &str) -> String {
    if format.is_empty() {
        return value.display();
    }
    match value {
        FieldValue::Integer(i) => localized(format_float(format, *i as f64)),
        FieldValue::Float(f) => localized(format_float(format, *f)),
        // Exact: no float in between.
        #[cfg(feature = "db-decimal")]
        FieldValue::Decimal(d) => localized(d.format(format)),
        // `FormatDateTime` patterns (`yyyy-mm-dd hh:nn`).
        #[cfg(feature = "db-datetime")]
        v @ (FieldValue::Date(_)
        | FieldValue::Time(_)
        | FieldValue::DateTime(_)
        | FieldValue::Timestamp(_)) => v
            .as_date_time()
            .map_or_else(|| v.display(), |dt| crate::datetime::format(format, dt)),
        FieldValue::Boolean(b) => match format.split_once(';') {
            Some((t, f)) => if *b { t } else { f }.to_string(),
            None if *b => format.to_string(),
            None => String::new(),
        },
        _ => value.display(),
    }
}

/// Whether `value` is a number a `FormatFloat` pattern formats.
fn is_number(value: &FieldValue) -> bool {
    match value {
        FieldValue::Integer(_) | FieldValue::Float(_) => true,
        #[cfg(feature = "db-decimal")]
        FieldValue::Decimal(_) => true,
        _ => false,
    }
}

/// A number formatted by `DisplayFormat`, in the locale's separators with
/// feature `i18n`.
#[inline]
fn localized(s: String) -> String {
    #[cfg(feature = "i18n")]
    {
        crate::i18n::localize_number(s)
    }
    #[cfg(not(feature = "i18n"))]
    {
        s
    }
}

/// Delphi's `FormatFloat` for the usual patterns: `0` and `#` digits, a
/// `.` and `,` (thousands), literal text around them (`$#,##0.00`), and
/// `positive;negative;zero` sections.
pub fn format_float(pattern: &str, v: f64) -> String {
    let sections: Vec<&str> = pattern.split(';').collect();
    let (section, sign) = if v == 0.0 && sections.len() > 2 && !sections[2].is_empty() {
        (sections[2], "")
    } else if v < 0.0 && sections.len() > 1 && !sections[1].is_empty() {
        (sections[1], "")
    } else {
        (sections[0], if v < 0.0 { "-" } else { "" })
    };
    let is_digit = |c: char| c == '0' || c == '#';
    let Some(start) = section.find(|c: char| is_digit(c) || c == '.') else {
        return section.to_string();
    };
    let end = section
        .rfind(is_digit)
        .map_or(start + 1, |i| i + 1)
        .max(start + 1);
    let (prefix, core, suffix) = (&section[..start], &section[start..end], &section[end..]);
    let (int_pat, frac_pat) = core.split_once('.').unwrap_or((core, ""));
    let min_int = int_pat.chars().filter(|c| *c == '0').count();
    let min_frac = frac_pat.chars().filter(|c| *c == '0').count();
    let max_frac = frac_pat.chars().filter(|c| is_digit(*c)).count();
    let thousands = int_pat.contains(',');
    let text = format!("{:.*}", max_frac, v.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut frac = frac.to_string();
    while frac.len() > min_frac && frac.ends_with('0') {
        frac.pop();
    }
    let mut int = int.trim_start_matches('0').to_string();
    while int.len() < min_int {
        int.insert(0, '0');
    }
    if thousands {
        let digits: Vec<char> = int.chars().collect();
        int = digits
            .iter()
            .enumerate()
            .fold(String::new(), |mut s, (i, c)| {
                if i > 0 && (digits.len() - i).is_multiple_of(3) {
                    s.push(',');
                }
                s.push(*c);
                s
            });
    }
    // Rounded to nothing: no sign.
    let sign = if int.trim_matches(|c| c == '0' || c == ',').is_empty()
        && frac.trim_matches('0').is_empty()
    {
        ""
    } else {
        sign
    };
    let number = if frac.is_empty() {
        int
    } else {
        format!("{int}.{frac}")
    };
    format!("{sign}{prefix}{number}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_float_patterns() {
        assert_eq!(format_float("0.00", 1.23456), "1.23");
        assert_eq!(format_float("#,##0.00", 1234567.5), "1,234,567.50");
        assert_eq!(format_float("$#,##0.00", -1234.5), "-$1,234.50");
        assert_eq!(format_float("0.##", 2.5), "2.5");
        assert_eq!(format_float("0.##", 2.0), "2");
        assert_eq!(format_float("000", 7.0), "007");
        assert_eq!(format_float("#.##", 0.5), ".5");
        assert_eq!(format_float("0;(0);zero", -3.0), "(3)");
        assert_eq!(format_float("0;(0);zero", 0.0), "zero");
        assert_eq!(format_float("0 %", 12.0), "12 %");
        assert_eq!(format_float("0.0", -0.01), "0.0");
    }

    #[test]
    fn display_text_by_kind() {
        assert_eq!(display_text(&FieldValue::Integer(1500), "#,##0"), "1,500");
        assert_eq!(display_text(&FieldValue::Boolean(true), "Yes;No"), "Yes");
        assert_eq!(display_text(&FieldValue::Boolean(false), "Yes;No"), "No");
        assert_eq!(display_text(&FieldValue::Text("a".into()), "0.00"), "a");
        assert_eq!(display_text(&FieldValue::Null, "0.00"), "");
        assert_eq!(display_text(&FieldValue::Float(1.5), ""), "1.5");
    }

    #[test]
    fn provider_flags_mark_key_fields_and_stream_only_when_changed() {
        let mut f = PersistentField::for_field(&Field::new("id", FieldKind::Integer));
        assert!(!f.in_key());
        let items = |f: &PersistentField| {
            let mut c = Collection::new();
            c.push(f.clone());
            c.to_items()
        };
        let plain = items(&f);
        assert!(
            !plain
                .iter()
                .any(|it| it.iter().any(|(k, _)| k == "ProviderFlags")),
            "the default is not streamed"
        );
        f.ext.provider_flags.include(ProviderFlag::InKey);
        assert!(f.in_key());
        let keyed = items(&f);
        let flags = keyed[0]
            .iter()
            .find(|(k, _)| k == "ProviderFlags")
            .map(|(_, v)| v.to_text())
            .unwrap_or_default();
        assert_eq!(flags, "[pfInUpdate, pfInWhere, pfInKey]");
        let mut back = PersistentField::default();
        for (k, v) in keyed[0].iter() {
            back.set_prop(k, v.clone()).unwrap();
        }
        assert!(back.in_key());
    }
}
