use std::collections::HashMap;

use super::super::Variable;
use ccl::graphics::Image;

pub const MAX_IMAGE_BYTES: usize = 65_536;
pub const PAGE_SIZE: u64 = 128;
pub const MAX_FIELDS: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Gray,
    Rgb,
    Rgba,
    Bgra,
}

impl PixelFormat {
    pub fn channels(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
            Self::Rgba | Self::Bgra => 4,
        }
    }
}

#[derive(Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn table(vars: &[Variable], fields: &HashMap<usize, Vec<Variable>>) -> Table {
    let mut columns = vec!["Name".into(), "Value".into()];
    for row in 0..vars.len() {
        if let Some(fields) = fields.get(&row) {
            for field in fields {
                if !columns[2..].contains(&field.name) && columns.len() < MAX_FIELDS as usize + 2 {
                    columns.push(field.name.clone());
                }
            }
        }
    }
    let rows = vars
        .iter()
        .enumerate()
        .map(|(row, var)| {
            let mut values = vec![var.name.clone(), var.value.clone()];
            for column in &columns[2..] {
                values.push(
                    fields
                        .get(&row)
                        .and_then(|f| f.iter().find(|v| &v.name == column))
                        .map(|v| v.value.clone())
                        .unwrap_or_default(),
                );
            }
            values
        })
        .collect();
    Table { columns, rows }
}

pub fn numeric(value: &str) -> Option<f64> {
    let value = value.trim();
    let (negative, unsigned) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let hex = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"));
    let n = if let Some(hex) = hex {
        let magnitude = u64::from_str_radix(hex, 16).ok()? as f64;
        if negative { -magnitude } else { magnitude }
    } else {
        value.parse::<f64>().ok()?
    };
    n.is_finite().then_some(n)
}

/// Neutralizes spreadsheet formula injection: non-numeric cells that start with
/// a formula trigger character get a leading single quote.
fn csv_cell(cell: &str) -> String {
    let risky = match cell.chars().next() {
        Some('\t' | '\r') => true,
        Some('=' | '+' | '-' | '@') => numeric(cell).is_none(),
        _ => false,
    };
    let text = if risky {
        format!("'{cell}")
    } else {
        cell.to_string()
    };
    format!("\"{}\"", text.replace('"', "\"\""))
}

pub fn series(table: &Table, column: usize) -> Vec<Option<f64>> {
    table
        .rows
        .iter()
        .map(|row| row.get(column).and_then(|v| numeric(v)))
        .collect()
}

pub fn image_bytes(width: usize, height: usize, format: PixelFormat) -> Result<usize, String> {
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return Err("Image dimensions must be between 1 and 1024.".into());
    }
    let size = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(format.channels()))
        .ok_or("Image dimensions overflow.")?;
    if size > MAX_IMAGE_BYTES {
        return Err(format!(
            "An image can load at most {MAX_IMAGE_BYTES} bytes. Choose smaller dimensions."
        ));
    }
    Ok(size)
}

pub fn pixels(
    values: &[Variable],
    width: usize,
    height: usize,
    format: PixelFormat,
) -> Result<Image, String> {
    let count = image_bytes(width, height, format)?;
    if values.len() < count {
        return Err(format!(
            "Image needs {count} bytes; only {} were returned.",
            values.len()
        ));
    }
    let bytes: Result<Vec<u8>, _> = values[..count]
        .iter()
        .map(|v| {
            let text = v.value.trim();
            let byte = text
                .strip_prefix("0x")
                .map_or_else(|| text.parse::<u8>(), |h| u8::from_str_radix(h, 16));
            byte.map_err(|_| format!("{} is not a byte (0-255): {}", v.name, v.value))
        })
        .collect();
    let bytes = bytes?;
    let mut image = Image::new(
        i32::try_from(width).map_err(|_| "Image width exceeds the renderer limit.")?,
        i32::try_from(height).map_err(|_| "Image height exceeds the renderer limit.")?,
    );
    for (pixel, data) in image
        .pixels
        .iter_mut()
        .zip(bytes.chunks_exact(format.channels()))
    {
        let (r, g, b, a) = match format {
            PixelFormat::Gray => (data[0], data[0], data[0], 255),
            PixelFormat::Rgb => (data[0], data[1], data[2], 255),
            PixelFormat::Rgba => (data[0], data[1], data[2], data[3]),
            PixelFormat::Bgra => (data[2], data[1], data[0], data[3]),
        };
        *pixel = u32::from_be_bytes([a, r, g, b]);
    }
    Ok(image)
}

pub fn csv(table: &Table) -> String {
    std::iter::once(&table.columns)
        .chain(table.rows.iter())
        .map(|row| {
            row.iter()
                .map(|cell| csv_cell(cell))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(name: &str, value: &str) -> Variable {
        Variable {
            name: name.into(),
            value: value.into(),
            type_name: None,
            reference: 0,
            evaluate_name: None,
            memory_reference: None,
            named_variables: None,
            indexed_variables: None,
        }
    }

    #[test]
    fn record_columns_union_fields_and_leave_missing_cells_empty() {
        let vars = [
            variable("[0]", "first"),
            variable("[1]", "second"),
            variable("[2]", "scalar"),
        ];
        let fields = HashMap::from([
            (0, vec![variable("name", "Alice"), variable("score", "10")]),
            (1, vec![variable("score", "11"), variable("active", "true")]),
        ]);
        let actual = table(&vars, &fields);
        assert_eq!(actual.columns, ["Name", "Value", "name", "score", "active"]);
        assert_eq!(
            actual.rows,
            [
                vec!["[0]", "first", "Alice", "10", ""],
                vec!["[1]", "second", "", "11", "true"],
                vec!["[2]", "scalar", "", "", ""],
            ]
        );
    }

    #[test]
    fn pixels_decode_all_channel_orders_and_reject_bad_input() {
        for (format, bytes, expected) in [
            (
                PixelFormat::Gray,
                vec!["0x12", "255"],
                vec![0xff121212, 0xffffffff],
            ),
            (
                PixelFormat::Rgb,
                vec!["1", "2", "3", "4", "5", "6"],
                vec![0xff010203, 0xff040506],
            ),
            (
                PixelFormat::Rgba,
                vec!["1", "2", "3", "4", "5", "6", "7", "8"],
                vec![0x04010203, 0x08050607],
            ),
            (
                PixelFormat::Bgra,
                vec!["1", "2", "3", "4", "5", "6", "7", "8"],
                vec![0x04030201, 0x08070605],
            ),
        ] {
            let values: Vec<_> = bytes.iter().map(|value| variable("byte", value)).collect();
            let image = pixels(&values, 2, 1, format).unwrap();
            assert_eq!((image.width, image.height), (2, 1));
            assert_eq!(image.pixels, expected, "{format:?}");
            assert!(pixels(&values[..values.len() - 1], 2, 1, format).is_err());
        }
        for invalid in ["256", "-1", "1.5", "NaN", "0x100", "bad"] {
            assert!(pixels(&[variable("bad", invalid)], 1, 1, PixelFormat::Gray).is_err());
        }
    }

    #[test]
    fn numeric_series_preserves_gaps_and_rejects_nonfinite_values() {
        let table = Table {
            columns: vec!["v".into()],
            rows: ["-2.5", "bad", "0x10", "NaN", "inf", "3e2"]
                .into_iter()
                .map(|v| vec![v.into()])
                .collect(),
        };
        assert_eq!(
            series(&table, 0),
            [Some(-2.5), None, Some(16.0), None, None, Some(300.0)]
        );
        assert_eq!(
            csv(&Table {
                columns: vec!["field".into()],
                rows: vec![vec!["a,\"b\"\nnext".into()]]
            }),
            "\"field\"\r\n\"a,\"\"b\"\"\nnext\""
        );
    }

    #[test]
    fn numeric_accepts_uppercase_and_negative_hex() {
        assert_eq!(numeric("0X10"), Some(16.0));
        assert_eq!(numeric("-0x10"), Some(-16.0));
        assert_eq!(numeric("-0xZ"), None);
    }

    #[test]
    fn csv_neutralises_formula_cells_but_keeps_numbers() {
        let table = Table {
            columns: vec!["v".into()],
            rows: [
                "=1+1", "+cmd", "-x", "@sum", "\tx", "\rx", "-5", "1e3", "-0x10", "plain",
            ]
            .into_iter()
            .map(|v| vec![v.into()])
            .collect(),
        };
        let expected = [
            "'=1+1", "'+cmd", "'-x", "'@sum", "'\tx", "'\rx", "-5", "1e3", "-0x10", "plain",
        ];
        let mut lines = vec!["\"v\"".to_string()];
        lines.extend(expected.iter().map(|v| format!("\"{v}\"")));
        assert_eq!(csv(&table), lines.join("\r\n"));
    }

    #[test]
    fn pixel_size_validation_bounds_allocation_before_loading() {
        assert_eq!(image_bytes(2, 3, PixelFormat::Rgba).unwrap(), 24);
        for (w, h) in [(0, 3), (1, 0), (1025, 1), (1024, 1024), (usize::MAX, 2)] {
            assert!(image_bytes(w, h, PixelFormat::Rgba).is_err());
        }
    }
}
