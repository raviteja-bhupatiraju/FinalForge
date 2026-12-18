//! `ParquetDataSet`: a Parquet file's rows.  Whole numbers, numbers,
//! text, booleans and binary columns keep their types; other types
//! (dates, timestamps, decimals, lists) are shown as text, and written
//! back as text.  A change rewrites the file.  The engine (Arrow and
//! `parquet`) is the `db-parquet` feature's.

use super::{Backend, engine};
use crate::app::App;

super::data_set_component! {
    /// `ParquetDataSet`: a Parquet file's rows.
    ParquetDataSet, "ParquetDataSet" {
        file_name: String = String::new(),
        /// `FileLocation` and `LocationPrompt` (see [`super::location`]).
        location: super::location::FileLocation = Default::default(),
    }
    published {
        #[meta(editor = "file", filter = "Parquet files (*.parquet)|*.parquet|All files (*.*)|*.*")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.file_name = v; }
        FileLocation: Str { get(s) s.location.location.clone(); set(s, v) s.set_file_location(v); }
        LocationPrompt: Ident { get(s) s.location.prompt; set(s, v) s.set_location_prompt(v); }
    }
}

impl ParquetDataSet {
    /// `FileLocation`: where the file is at run time.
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

impl super::DataSet for ParquetDataSet {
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
        engine::open("parquet", &[("file".into(), file)])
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

/// The Arrow / `parquet` engine.
#[cfg(feature = "db-parquet")]
pub mod native {
    use std::sync::Arc;

    use arrow_array::{
        Array, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int64Array, RecordBatch,
        StringArray,
    };
    use arrow_schema::{DataType, Field as ArrowField, Schema};

    use crate::db::engine::param;
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row};

    /// A file (`file`).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        Ok(Box::new(ParquetFile {
            path: param(params, "file").to_string(),
        }))
    }

    pub struct ParquetFile {
        pub path: String,
    }

    fn kind_of(t: &DataType) -> FieldKind {
        match t {
            DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::Int64
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64 => FieldKind::Integer,
            DataType::Float16 | DataType::Float32 | DataType::Float64 => FieldKind::Float,
            DataType::Boolean => FieldKind::Boolean,
            #[cfg(feature = "db-decimal")]
            DataType::Decimal128(..) | DataType::Decimal256(..) => FieldKind::Decimal,
            #[cfg(feature = "db-datetime")]
            DataType::Date32 | DataType::Date64 => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            DataType::Time32(_) | DataType::Time64(_) => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            DataType::Timestamp(_, None) => FieldKind::DateTime,
            #[cfg(feature = "db-datetime")]
            DataType::Timestamp(_, Some(_)) => FieldKind::Timestamp,
            DataType::Binary
            | DataType::LargeBinary
            | DataType::BinaryView
            | DataType::FixedSizeBinary(_) => FieldKind::Blob,
            _ => FieldKind::Text,
        }
    }

    /// Column `a`'s values as `kind`.
    fn column(a: &ArrayRef, kind: FieldKind) -> Result<Vec<FieldValue>, String> {
        let cast = |to: &DataType| arrow_cast::cast(a, to).map_err(|e| e.to_string());
        let nulls = |i: usize| a.is_null(i);
        Ok(match kind {
            FieldKind::Integer => {
                let c = cast(&DataType::Int64)?;
                let c = c
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .ok_or("not whole numbers")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Integer(c.value(i))
                        }
                    })
                    .collect()
            }
            FieldKind::Float => {
                let c = cast(&DataType::Float64)?;
                let c = c
                    .as_any()
                    .downcast_ref::<Float64Array>()
                    .ok_or("not numbers")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Float(c.value(i))
                        }
                    })
                    .collect()
            }
            FieldKind::Boolean => {
                let c = a
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .ok_or("not booleans")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Boolean(c.value(i))
                        }
                    })
                    .collect()
            }
            FieldKind::Blob => {
                let c = cast(&DataType::Binary)?;
                let c = c
                    .as_any()
                    .downcast_ref::<BinaryArray>()
                    .ok_or("not binary")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Blob(c.value(i).to_vec())
                        }
                    })
                    .collect()
            }
            // Exact: the digits arrow shows (`12.50`), read as a decimal.
            #[cfg(feature = "db-decimal")]
            FieldKind::Decimal | FieldKind::Currency => {
                let f = arrow_cast::display::ArrayFormatter::try_new(
                    a.as_ref(),
                    &arrow_cast::display::FormatOptions::default(),
                )
                .map_err(|e| e.to_string())?;
                (0..a.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            let t = f.value(i).to_string();
                            crate::db::Decimal::parse(&t)
                                .map_or(FieldValue::Text(t), FieldValue::Decimal)
                        }
                    })
                    .collect()
            }
            #[cfg(feature = "db-datetime")]
            FieldKind::Date => {
                let c = cast(&DataType::Date32)?;
                let c = c
                    .as_any()
                    .downcast_ref::<arrow_array::Date32Array>()
                    .ok_or("not dates")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Date(crate::db::temporal::Date(c.value(i)))
                        }
                    })
                    .collect()
            }
            #[cfg(feature = "db-datetime")]
            FieldKind::Time => {
                let c = cast(&DataType::Time64(arrow_schema::TimeUnit::Microsecond))?;
                let c = c
                    .as_any()
                    .downcast_ref::<arrow_array::Time64MicrosecondArray>()
                    .ok_or("not times")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Time(crate::db::temporal::Time(c.value(i)))
                        }
                    })
                    .collect()
            }
            #[cfg(feature = "db-datetime")]
            FieldKind::DateTime => {
                let c = cast(&DataType::Timestamp(
                    arrow_schema::TimeUnit::Microsecond,
                    None,
                ))?;
                let c = c
                    .as_any()
                    .downcast_ref::<arrow_array::TimestampMicrosecondArray>()
                    .ok_or("not timestamps")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::DateTime(crate::db::temporal::DateTime(c.value(i)))
                        }
                    })
                    .collect()
            }
            // The instant, in UTC (the file's own zone name is not kept).
            #[cfg(feature = "db-datetime")]
            FieldKind::Timestamp => {
                let c = cast(&DataType::Timestamp(
                    arrow_schema::TimeUnit::Microsecond,
                    Some("UTC".into()),
                ))?;
                let c = c
                    .as_any()
                    .downcast_ref::<arrow_array::TimestampMicrosecondArray>()
                    .ok_or("not timestamps")?;
                (0..c.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Timestamp(crate::db::temporal::Timestamp::new(
                                c.value(i),
                                0,
                            ))
                        }
                    })
                    .collect()
            }
            _ => {
                // Any type has a text form.
                let f = arrow_cast::display::ArrayFormatter::try_new(
                    a.as_ref(),
                    &arrow_cast::display::FormatOptions::default(),
                )
                .map_err(|e| e.to_string())?;
                (0..a.len())
                    .map(|i| {
                        if nulls(i) {
                            FieldValue::Null
                        } else {
                            FieldValue::Text(f.value(i).to_string())
                        }
                    })
                    .collect()
            }
        })
    }

    impl Backend for ParquetFile {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let file =
                std::fs::File::open(&self.path).map_err(|e| format!("{}: {e}", self.path))?;
            let builder =
                parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)
                    .map_err(|e| format!("{}: {e}", self.path))?;
            let fields: Vec<Field> = builder
                .schema()
                .fields()
                .iter()
                .map(|f| Field::new(f.name().clone(), kind_of(f.data_type())))
                .collect();
            let mut rows = Vec::new();
            for batch in builder.build().map_err(|e| e.to_string())? {
                let batch = batch.map_err(|e| e.to_string())?;
                // Each column's values move into the rows, in order.
                let mut columns: Vec<std::vec::IntoIter<FieldValue>> = batch
                    .columns()
                    .iter()
                    .zip(&fields)
                    .map(|(a, f)| column(a, f.kind).map(Vec::into_iter))
                    .collect::<Result<_, _>>()?;
                rows.extend((0..batch.num_rows()).map(|_| {
                    Row {
                        key: None,
                        values: columns
                            .iter_mut()
                            .map(|c| c.next().unwrap_or(FieldValue::Null))
                            .collect(),
                    }
                }));
            }
            Ok((fields, rows))
        }
        fn whole_table(&self) -> bool {
            true
        }
        fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
            let at = |i: usize| {
                rows.iter()
                    .map(move |r| r.values.get(i).unwrap_or(&FieldValue::Null))
            };
            let arrays: Vec<ArrayRef> = fields
                .iter()
                .enumerate()
                .map(|(i, f)| -> ArrayRef {
                    match f.kind {
                        FieldKind::Integer => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Integer(n) = v {
                                        Some(*n)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<Int64Array>(),
                        ),
                        FieldKind::Float => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Float(n) = v {
                                        Some(*n)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<Float64Array>(),
                        ),
                        FieldKind::Boolean => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Boolean(b) = v {
                                        Some(*b)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<BooleanArray>(),
                        ),
                        FieldKind::Blob => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Blob(b) = v {
                                        Some(b.as_slice())
                                    } else {
                                        None
                                    }
                                })
                                .collect::<BinaryArray>(),
                        ),
                        #[cfg(feature = "db-decimal")]
                        FieldKind::Decimal | FieldKind::Currency => {
                            // As many decimals as the column's most precise value.
                            let scale = at(i)
                                .filter_map(|v| {
                                    if let FieldValue::Decimal(d) = v {
                                        Some(d.scale())
                                    } else {
                                        None
                                    }
                                })
                                .max()
                                .unwrap_or(0);
                            let a: arrow_array::Decimal128Array = at(i)
                                .map(|v| {
                                    if let FieldValue::Decimal(d) = v {
                                        d.rescale(scale).map(|d| d.mantissa())
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            match a.clone().with_precision_and_scale(38, scale as i8) {
                                Ok(a) => Arc::new(a),
                                Err(_) => Arc::new(a),
                            }
                        }
                        #[cfg(feature = "db-datetime")]
                        FieldKind::Date => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Date(d) = v {
                                        Some(d.0)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<arrow_array::Date32Array>(),
                        ),
                        #[cfg(feature = "db-datetime")]
                        FieldKind::Time => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Time(t) = v {
                                        Some(t.0)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<arrow_array::Time64MicrosecondArray>(),
                        ),
                        #[cfg(feature = "db-datetime")]
                        FieldKind::DateTime => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::DateTime(t) = v {
                                        Some(t.0)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<arrow_array::TimestampMicrosecondArray>(),
                        ),
                        #[cfg(feature = "db-datetime")]
                        FieldKind::Timestamp => Arc::new(
                            at(i)
                                .map(|v| {
                                    if let FieldValue::Timestamp(t) = v {
                                        Some(t.micros)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<arrow_array::TimestampMicrosecondArray>()
                                .with_timezone("UTC"),
                        ),
                        // Text, and a GUID as its text.
                        _ => Arc::new(
                            at(i)
                                .map(|v| (!v.is_null()).then(|| v.display()))
                                .collect::<StringArray>(),
                        ),
                    }
                })
                .collect();
            let schema = Arc::new(Schema::new(
                fields
                    .iter()
                    .zip(&arrays)
                    .map(|(f, a)| ArrowField::new(&f.name, a.data_type().clone(), true))
                    .collect::<Vec<_>>(),
            ));
            let batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|e| e.to_string())?;
            // Written beside the file, then moved over it: a failure keeps the old file.
            let tmp = crate::fsutil::temp_sibling(std::path::Path::new(&self.path));
            let result = (|| -> Result<(), String> {
                let file =
                    std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
                let mut w = parquet::arrow::ArrowWriter::try_new(file, schema, None)
                    .map_err(|e| e.to_string())?;
                w.write(&batch).map_err(|e| e.to_string())?;
                w.close().map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, &self.path).map_err(|e| format!("{}: {e}", self.path))
            })();
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            result
        }
    }
}
