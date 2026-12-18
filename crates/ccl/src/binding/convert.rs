//! Value conversion for bindings: converters (`IValueConverter`), by name
//! or as closures, the kind coercion between a source property and a
//! target property, and `FormatString`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::reflect::{PropKind, Value};
use crate::types::Color;

/// `IValueConverter`: source value to target value (`convert`) and back
/// (`convert_back`, for two-way bindings).  `parameter` is the binding's
/// `ConverterParameter`.
pub trait Converter {
    fn convert(&self, value: &Value, parameter: &str) -> Result<Value, String>;
    fn convert_back(&self, value: &Value, _parameter: &str) -> Result<Value, String> {
        Ok(value.clone())
    }
}

/// A converter made of two closures.
pub struct FnConverter<F, B> {
    pub convert: F,
    pub back: B,
}

impl<F, B> Converter for FnConverter<F, B>
where
    F: Fn(&Value, &str) -> Result<Value, String>,
    B: Fn(&Value, &str) -> Result<Value, String>,
{
    fn convert(&self, value: &Value, parameter: &str) -> Result<Value, String> {
        (self.convert)(value, parameter)
    }
    fn convert_back(&self, value: &Value, parameter: &str) -> Result<Value, String> {
        (self.back)(value, parameter)
    }
}

/// A converter from two closures.
pub fn converter(
    convert: impl Fn(&Value, &str) -> Result<Value, String> + 'static,
    back: impl Fn(&Value, &str) -> Result<Value, String> + 'static,
) -> Rc<dyn Converter> {
    Rc::new(FnConverter { convert, back })
}

thread_local! {
    static CONVERTERS: RefCell<Vec<(String, Rc<dyn Converter>)>> = const { RefCell::new(Vec::new()) };
}

/// Makes `conv` known as `name` for the `Converter` property of bindings
/// (`.rfm`: `Converter = 'Celsius'`).  Built in: `Not` (a boolean
/// inverted), `Upper`, `Lower`, `Trim`, `IsEmpty`, `IsNotEmpty`.
pub fn register_converter(name: &str, conv: Rc<dyn Converter>) {
    CONVERTERS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        c.push((name.to_string(), conv));
    });
}

/// The names of the built-in converters and of those registered (what a
/// designer offers for `Converter`).
pub fn converter_names() -> Vec<String> {
    let mut out: Vec<String> = ["Not", "Upper", "Lower", "Trim", "IsEmpty", "IsNotEmpty"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    CONVERTERS.with(|c| {
        for (n, _) in c.borrow().iter() {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(n)) {
                out.push(n.clone());
            }
        }
    });
    out
}

/// The converter registered (or built in) as `name`.
pub fn find_converter(name: &str) -> Option<Rc<dyn Converter>> {
    if let Some(c) = CONVERTERS.with(|c| {
        c.borrow()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, c)| c.clone())
    }) {
        return Some(c);
    }
    let b: Rc<dyn Converter> = match name.to_ascii_lowercase().as_str() {
        "not" => converter(
            |v, _| Ok(Value::Bool(!v.as_bool().unwrap_or(false))),
            |v, _| Ok(Value::Bool(!v.as_bool().unwrap_or(false))),
        ),
        "upper" => converter(
            |v, _| Ok(Value::Str(v.to_text().to_uppercase())),
            |v, _| Ok(v.clone()),
        ),
        "lower" => converter(
            |v, _| Ok(Value::Str(v.to_text().to_lowercase())),
            |v, _| Ok(v.clone()),
        ),
        "trim" => converter(
            |v, _| Ok(Value::Str(v.to_text().trim().to_string())),
            |v, _| Ok(Value::Str(v.to_text().trim().to_string())),
        ),
        "isempty" => converter(
            |v, _| Ok(Value::Bool(v.to_text().is_empty())),
            |_, _| Err("IsEmpty is one-way".into()),
        ),
        "isnotempty" => converter(
            |v, _| Ok(Value::Bool(!v.to_text().is_empty())),
            |_, _| Err("IsNotEmpty is one-way".into()),
        ),
        _ => return None,
    };
    Some(b)
}

/// `value` as a value of a property of `kind` (a number as text for an
/// edit's `Text`, text parsed for a number); `Err` says why it cannot be.
pub fn coerce(value: &Value, kind: PropKind) -> Result<Value, String> {
    let text = || value.to_text();
    Ok(match kind {
        PropKind::Str => match value {
            Value::Str(_) => value.clone(),
            _ => Value::Str(text()),
        },
        PropKind::Int => match value {
            Value::Int(_) => value.clone(),
            Value::Nil => Value::Int(0),
            Value::Float(f) => Value::Int(f.round() as i64),
            Value::Bool(b) => Value::Int(i64::from(*b)),
            Value::Color(c) => Value::Int(color_int(*c)),
            _ => {
                let t = text();
                let t = t.trim();
                if t.is_empty() {
                    Value::Int(0)
                } else {
                    Value::Int(
                        t.parse::<i64>()
                            .map_err(|_| format!("'{t}' is not a whole number"))?,
                    )
                }
            }
        },
        PropKind::Float => match value {
            Value::Float(_) => value.clone(),
            Value::Int(i) => Value::Float(*i as f64),
            Value::Nil => Value::Float(0.0),
            _ => {
                let t = text();
                let t = t.trim();
                if t.is_empty() {
                    Value::Float(0.0)
                } else {
                    Value::Float(
                        t.parse::<f64>()
                            .map_err(|_| format!("'{t}' is not a number"))?,
                    )
                }
            }
        },
        PropKind::Bool => Value::Bool(
            value
                .as_bool()
                .ok_or_else(|| format!("'{}' is not True or False", text()))?,
        ),
        PropKind::Ident => match value {
            Value::Ident(_) => value.clone(),
            _ => Value::Ident(text()),
        },
        PropKind::Strings => match value {
            Value::List(_) => value.clone(),
            _ => Value::List(text().lines().map(str::to_string).collect()),
        },
        PropKind::Color => match value {
            Value::Color(_) => value.clone(),
            Value::Int(i) => Value::Color(
                Color::from_int(*i as u32).ok_or_else(|| format!("{i} is not a color"))?,
            ),
            Value::Nil => Value::Color(Color::DEFAULT),
            _ => {
                let t = text();
                let t = t.trim();
                Value::Color(if t.is_empty() {
                    Color::DEFAULT
                } else {
                    Color::from_rfm(t).ok_or_else(|| format!("'{t}' is not a color"))?
                })
            }
        },
        PropKind::Picture => match value {
            Value::Picture(_) => value.clone(),
            Value::Nil => Value::Picture(None),
            Value::Str(s) if s.is_empty() => Value::Picture(None),
            _ => return Err(format!("'{}' is not a picture", text())),
        },
        _ => value.clone(),
    })
}

/// A color as a `TColor` integer (`$00BBGGRR`; system colors as their
/// `$80xxxxxx` form), what an integer field stores.
pub fn color_int(c: Color) -> i64 {
    match c {
        Color::Rgb(r, g, b) => i64::from(r) | (i64::from(g) << 8) | (i64::from(b) << 16),
        _ => c
            .to_rfm()
            .strip_prefix('$')
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .map_or(0, |v| v as i32 as i64),
    }
}

/// `String.Format`-like formatting of one value: `{0}` is replaced by it,
/// `{0:N2}` / `{0:F1}` / `{0:P0}` / `{0:D4}` format numbers (.NET), and a
/// pattern without braces is a `FormatFloat` pattern (`#,##0.00`,
/// `0.0`) for numbers or the text itself with `%s` replaced.
pub fn format_value(format: &str, value: &Value) -> String {
    if format.is_empty() {
        return value.to_text();
    }
    if let Some(start) = format.find("{0") {
        let Some(end) = format[start..].find('}').map(|e| start + e) else {
            return value.to_text();
        };
        let spec = format[start + 2..end].strip_prefix(':').unwrap_or("");
        let body = format_spec(spec, value);
        return format!("{}{}{}", &format[..start], body, &format[end + 1..]);
    }
    if format.contains("%s") {
        return format.replace("%s", &value.to_text());
    }
    match number(value) {
        Some(f) => format_float(format, f),
        None => value.to_text(),
    }
}

/// The number a value is (or a text holding one), for numeric formats.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(_) | Value::Float(_) => value.as_float(),
        Value::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn format_spec(spec: &str, value: &Value) -> String {
    let Some(f) = number(value) else {
        return value.to_text();
    };
    let mut chars = spec.chars();
    let Some(code) = chars.next() else {
        return value.to_text();
    };
    // Bounded: `{0:N999999999}` would otherwise ask for a gigabyte of zeros.
    let digits: Option<usize> = chars.as_str().parse::<usize>().ok().map(|d| d.min(64));
    match code.to_ascii_uppercase() {
        'N' => group(&format!("{:.*}", digits.unwrap_or(2), f)),
        'F' => format!("{:.*}", digits.unwrap_or(2), f),
        'P' => format!("{:.*} %", digits.unwrap_or(2), f * 100.0),
        'D' => format!("{:0width$}", f as i64, width = digits.unwrap_or(0)),
        'X' => format!("{:X}", f as i64),
        'E' => format!("{:.*e}", digits.unwrap_or(6), f),
        _ => format_float(spec, f),
    }
}

/// Thousands separators in a plain number (`1234.5` -> `1,234.5`).
fn group(num: &str) -> String {
    let (sign, rest) = num.strip_prefix('-').map_or(("", num), |r| ("-", r));
    let (int, frac) = rest
        .split_once('.')
        .map_or((rest, None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

/// Delphi's `FormatFloat` for the usual patterns: `0` digits, `#`
/// optional digits, `,` thousands, `.` decimals.
pub fn format_float(pattern: &str, f: f64) -> String {
    let (int_pat, frac_pat) = pattern
        .split_once('.')
        .map_or((pattern, ""), |(a, b)| (a, b));
    let decimals = frac_pat.chars().filter(|c| *c == '0' || *c == '#').count();
    let min_decimals = frac_pat.chars().filter(|c| *c == '0').count();
    let mut s = format!("{:.*}", decimals, f);
    if decimals > min_decimals && s.contains('.') {
        while s.ends_with('0') && s.len() - s.find('.').unwrap() - 1 > min_decimals {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    let min_int = int_pat.chars().filter(|c| *c == '0').count();
    let (sign, body) = s.strip_prefix('-').map_or(("", s.as_str()), |b| ("-", b));
    let (int, frac) = body
        .split_once('.')
        .map_or((body, None), |(a, b)| (a, Some(b)));
    let mut int = int.to_string();
    if min_int == 0 && int == "0" && frac.is_some() {
        int.clear();
    }
    while int.len() < min_int {
        int.insert(0, '0');
    }
    let int = if int_pat.contains(',') {
        group(&int)
    } else {
        int
    };
    match frac {
        Some(fr) => format!("{sign}{int}.{fr}"),
        None => format!("{sign}{int}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_value_applies_braced_and_pattern_formats() {
        assert_eq!(format_value("{0:N2}", &Value::Float(1234.5)), "1,234.50");
        assert_eq!(
            format_value("Total: {0:F1} EUR", &Value::Int(3)),
            "Total: 3.0 EUR"
        );
        assert_eq!(
            format_value("#,##0.00", &Value::Float(-1234.567)),
            "-1,234.57"
        );
        assert_eq!(format_value("0.##", &Value::Float(2.5)), "2.5");
        assert_eq!(format_value("{0:P0}", &Value::Float(0.25)), "25 %");
        assert_eq!(
            format_value("Hello %s", &Value::Str("Ada".into())),
            "Hello Ada"
        );
        assert_eq!(
            coerce(&Value::Str(" 42 ".into()), PropKind::Int),
            Ok(Value::Int(42))
        );
        assert!(coerce(&Value::Str("x".into()), PropKind::Float).is_err());
    }
}
