//! Axis arithmetic: value <-> position transforms (linear, logarithmic,
//! time, category), "nice" tick generation with minor ticks, and number
//! formats (fixed, scientific, engineering, SI prefixes, dates).

use std::cmp::Ordering;

/// How an axis maps values to positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScaleKind {
    #[default]
    Linear,
    Log,
    /// Values are `TDateTime` (days since 1899-12-30).
    Time,
    /// Values are indices 0, 1, 2...; labels come from the data.
    Category,
}

/// A value range on one axis and how it maps to 0..1.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub lo: f64,
    pub hi: f64,
    pub kind: ScaleKind,
    pub inverted: bool,
}

impl Transform {
    pub fn new(lo: f64, hi: f64, kind: ScaleKind, inverted: bool) -> Self {
        Transform {
            lo,
            hi,
            kind,
            inverted,
        }
    }
    /// The value as the linear coordinate the range is laid out in.
    #[inline]
    pub fn t(&self, v: f64) -> f64 {
        if self.kind == ScaleKind::Log {
            v.max(1e-300).log10()
        } else {
            v
        }
    }
    /// The fraction 0..1 of `v` along the axis (not clamped).
    #[inline]
    pub fn frac(&self, v: f64) -> f64 {
        let (a, b) = (self.t(self.lo), self.t(self.hi));
        let f = (self.t(v) - a) / (b - a).abs().max(1e-300).copysign(b - a);
        if self.inverted { 1.0 - f } else { f }
    }
    /// The value at fraction `f`.
    pub fn value(&self, f: f64) -> f64 {
        let f = if self.inverted { 1.0 - f } else { f };
        let (a, b) = (self.t(self.lo), self.t(self.hi));
        let t = a + f * (b - a);
        if self.kind == ScaleKind::Log {
            10f64.powf(t)
        } else {
            t
        }
    }
    pub fn is_log(&self) -> bool {
        self.kind == ScaleKind::Log
    }
    /// The ticks of the range for about `target` major steps.
    pub fn ticks(&self, target: usize) -> Ticks {
        let (lo, hi) = (self.lo.min(self.hi), self.lo.max(self.hi));
        match self.kind {
            ScaleKind::Linear => linear_ticks(lo, hi, target),
            ScaleKind::Log => log_ticks(lo, hi, target),
            ScaleKind::Time => time_ticks(lo, hi, target),
            ScaleKind::Category => category_ticks(lo, hi, target),
        }
    }
}

/// Major and minor tick positions of an axis.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ticks {
    pub major: Vec<f64>,
    pub minor: Vec<f64>,
    /// The distance between major ticks (0 for a logarithmic axis).
    pub step: f64,
    /// For a time axis, the date format that suits the step.
    pub time_format: Option<&'static str>,
}

/// "Nice" tick steps for `lo..hi` in about `n` steps, from the last one
/// at or below `lo` to the first at or above `hi` (what the extent of a
/// chart is rounded to).
pub fn ticks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater)
        || !lo.is_finite()
        || !hi.is_finite()
    {
        return vec![lo];
    }
    let raw = (hi - lo) / n.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    let start = (lo / step).floor() * step;
    let mut out = Vec::new();
    let mut v = start;
    loop {
        out.push((v / step).round() * step);
        if v >= hi - step * 1e-9 || out.len() > 1000 {
            break;
        }
        v += step;
    }
    out
}

/// The step of a linear axis for `span` in about `n` steps: 1, 2 or 5
/// times a power of ten.
pub fn nice_step(span: f64, n: usize) -> f64 {
    if span.partial_cmp(&0.0) != Some(Ordering::Greater) || !span.is_finite() {
        return 1.0;
    }
    let raw = span / n.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let m = raw / mag;
    let f = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    f * mag
}

/// Linear ticks inside `lo..hi`, with minor ticks between the majors.
pub fn linear_ticks(lo: f64, hi: f64, n: usize) -> Ticks {
    if hi.partial_cmp(&lo) != Some(Ordering::Greater) || !lo.is_finite() || !hi.is_finite() {
        return Ticks {
            major: vec![lo],
            step: 1.0,
            ..Default::default()
        };
    }
    let step = nice_step(hi - lo, n);
    let eps = step * 1e-9;
    let first = (lo / step - 1e-9).ceil() as i64;
    let last = (hi / step + 1e-9).floor() as i64;
    let mut major = Vec::new();
    for i in first..=last.min(first + 2000) {
        major.push(round_to(i as f64 * step, step));
    }
    // Minor: 5 subdivisions of a step starting with 1 or 5, 4 for a 2.
    let mantissa = step / 10f64.powf(step.log10().floor());
    let sub = if (mantissa - 2.0).abs() < 1e-6 { 4 } else { 5 };
    let ms = step / sub as f64;
    let mfirst = (lo / ms - 1e-9).ceil() as i64;
    let mlast = (hi / ms + 1e-9).floor() as i64;
    let mut minor = Vec::new();
    for i in mfirst..=mlast.min(mfirst + 10_000) {
        if i.rem_euclid(sub as i64) != 0 {
            let v = round_to(i as f64 * ms, ms);
            if v >= lo - eps && v <= hi + eps {
                minor.push(v);
            }
        }
    }
    Ticks {
        major,
        minor,
        step,
        time_format: None,
    }
}

fn round_to(v: f64, step: f64) -> f64 {
    // Removes the noise of i * step (0.30000000000000004).
    let digits = (-step.abs().log10().floor()).clamp(-300.0, 300.0) as i32 + 3;
    if digits > 0 && digits < 300 {
        let p = 10f64.powi(digits);
        (v * p).round() / p
    } else {
        v
    }
}

/// Decade ticks of a logarithmic axis, with 2..9 times the decade as
/// minor ticks (a decade step above 1 when the range is very wide).
pub fn log_ticks(lo: f64, hi: f64, n: usize) -> Ticks {
    let lo = lo.max(1e-300);
    let hi = hi.max(lo * 1.0000001);
    let (a, b) = (lo.log10().floor() as i32, hi.log10().ceil() as i32);
    let decades = (b - a).max(1) as usize;
    let skip = (decades / n.max(2)).max(1) as i32;
    let mut major = Vec::new();
    let mut minor = Vec::new();
    let mut e = a;
    while e <= b {
        let v = 10f64.powi(e);
        if v >= lo * (1.0 - 1e-9) && v <= hi * (1.0 + 1e-9) {
            major.push(v);
        }
        if skip == 1 {
            for m in 2..10 {
                let w = v * m as f64;
                if w > lo && w < hi {
                    minor.push(w);
                }
            }
        }
        e += 1;
    }
    if skip > 1 {
        major.retain(|v| ((v.log10().round() as i32) - a).rem_euclid(skip) == 0);
    }
    Ticks {
        major,
        minor,
        step: 0.0,
        time_format: None,
    }
}

/// Integer ticks of a category axis (one per category when they fit).
pub fn category_ticks(lo: f64, hi: f64, n: usize) -> Ticks {
    let count = (hi - lo).round().max(1.0) as usize;
    let skip = (count / n.max(1).max(1)).max(1);
    let first = lo.ceil().max(0.0) as i64;
    let major = (first..=hi.floor() as i64)
        .filter(|i| (*i as usize).is_multiple_of(skip))
        .map(|i| i as f64)
        .collect();
    Ticks {
        major,
        minor: Vec::new(),
        step: skip as f64,
        time_format: None,
    }
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/// Days since 1899-12-30 of a civil date.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> f64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468 + 25_569) as f64
}

/// `TDateTime` as (year, month, day, hour, minute, second).
pub fn date_parts(v: f64) -> (i64, u32, u32, u32, u32, u32) {
    let days = v.floor() as i64;
    let secs = ((v - v.floor()) * 86400.0).round() as u32;
    let (days, secs) = if secs >= 86400 {
        (days + 1, 0)
    } else {
        (days, secs)
    };
    let z = days - 25569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, secs / 3600, (secs / 60) % 60, secs % 60)
}

/// A date formatted with `yyyy`, `yy`, `mm`, `dd`, `hh`, `nn`, `ss`.
pub fn format_date_time(v: f64, format: &str) -> String {
    let (y, mo, d, h, mi, s) = date_parts(v);
    format
        .replace("yyyy", &format!("{y:04}"))
        .replace("yy", &format!("{:02}", y.rem_euclid(100)))
        .replace("mm", &format!("{mo:02}"))
        .replace("dd", &format!("{d:02}"))
        .replace("hh", &format!("{h:02}"))
        .replace("nn", &format!("{mi:02}"))
        .replace("ss", &format!("{s:02}"))
}

const SEC: f64 = 1.0 / 86400.0;

/// Calendar-aligned ticks: seconds to years, with a format for the step.
pub fn time_ticks(lo: f64, hi: f64, n: usize) -> Ticks {
    if hi.partial_cmp(&lo) != Some(Ordering::Greater) || !lo.is_finite() || !hi.is_finite() {
        return Ticks {
            major: vec![lo],
            time_format: Some("yyyy-mm-dd"),
            ..Default::default()
        };
    }
    let span = hi - lo;
    // (step in days, format, sub-ticks)
    const STEPS: [(f64, &str, u32); 21] = [
        (1.0 * SEC, "hh:nn:ss", 5),
        (2.0 * SEC, "hh:nn:ss", 4),
        (5.0 * SEC, "hh:nn:ss", 5),
        (10.0 * SEC, "hh:nn:ss", 5),
        (15.0 * SEC, "hh:nn:ss", 3),
        (30.0 * SEC, "hh:nn:ss", 3),
        (60.0 * SEC, "hh:nn", 6),
        (120.0 * SEC, "hh:nn", 4),
        (300.0 * SEC, "hh:nn", 5),
        (600.0 * SEC, "hh:nn", 5),
        (900.0 * SEC, "hh:nn", 3),
        (1800.0 * SEC, "hh:nn", 3),
        (3600.0 * SEC, "dd hh:nn", 6),
        (3.0 * 3600.0 * SEC, "dd hh:nn", 3),
        (6.0 * 3600.0 * SEC, "dd hh:nn", 6),
        (12.0 * 3600.0 * SEC, "dd hh:nn", 4),
        (1.0, "yyyy-mm-dd", 4),
        (2.0, "yyyy-mm-dd", 2),
        (7.0, "yyyy-mm-dd", 7),
        (14.0, "yyyy-mm-dd", 2),
        (0.0, "", 0),
    ];
    for &(step, fmt, sub) in STEPS.iter().filter(|s| s.0 > 0.0) {
        if span / step <= n as f64 {
            // Whole steps from a multiple of the step (weeks from a Monday).
            let origin = if (step - 7.0).abs() < 1e-9 || (step - 14.0).abs() < 1e-9 {
                2.0
            } else {
                0.0
            };
            let first = ((lo - origin) / step - 1e-9).ceil() as i64;
            let last = ((hi - origin) / step + 1e-9).floor() as i64;
            let major: Vec<f64> = (first..=last.min(first + 2000))
                .map(|i| origin + i as f64 * step)
                .collect();
            let ms = step / sub.max(1) as f64;
            let mfirst = ((lo - origin) / ms - 1e-9).ceil() as i64;
            let mlast = ((hi - origin) / ms + 1e-9).floor() as i64;
            let minor = (mfirst..=mlast.min(mfirst + 5000))
                .filter(|i| i.rem_euclid(sub.max(1) as i64) != 0)
                .map(|i| origin + i as f64 * ms)
                .collect();
            return Ticks {
                major,
                minor,
                step,
                time_format: Some(fmt),
            };
        }
    }
    // Months, then years.
    let (y0, m0, _, _, _, _) = date_parts(lo);
    let (y1, ..) = date_parts(hi);
    for months in [1u32, 2, 3, 6] {
        let count = span / (30.4375 * months as f64);
        if count <= n as f64 {
            let mut major = Vec::new();
            let mut y = y0;
            let mut m = ((m0 - 1) / months) * months + 1;
            loop {
                let v = days_from_civil(y, m, 1);
                if v > hi {
                    break;
                }
                if v >= lo {
                    major.push(v);
                }
                m += months;
                while m > 12 {
                    m -= 12;
                    y += 1;
                }
                if major.len() > 2000 {
                    break;
                }
            }
            let minor = Vec::new();
            return Ticks {
                major,
                minor,
                step: 30.4375 * months as f64,
                time_format: Some("yyyy-mm"),
            };
        }
    }
    let years = nice_step((y1 - y0).max(1) as f64, n).max(1.0) as i64;
    let mut major = Vec::new();
    let mut y = (y0.div_euclid(years)) * years;
    while y <= y1 + years {
        let v = days_from_civil(y, 1, 1);
        if v >= lo && v <= hi {
            major.push(v);
        }
        y += years;
        if major.len() > 2000 {
            break;
        }
    }
    Ticks {
        major,
        minor: Vec::new(),
        step: 365.25 * years as f64,
        time_format: Some("yyyy"),
    }
}

// ---------------------------------------------------------------------------
// Numbers
// ---------------------------------------------------------------------------

ccl::ccl_enum! {
    /// How an axis writes its numbers.
    #[derive(Default)]
    pub enum NumberFormat {
        /// Plain, or scientific for very large and very small values.
        #[default]
        Auto => "nfAuto",
        /// Plain decimals (as many as the tick step needs).
        Fixed => "nfFixed",
        /// `1.2e-3`.
        Scientific => "nfScientific",
        /// `12e-3`: the exponent a multiple of three.
        Engineering => "nfEngineering",
        /// `1.2m`, `15k`: SI prefixes.
        SI => "nfSI",
        /// The value times 100 and a `%`.
        Percent => "nfPercent",
    }
}

/// `v` rounded to `digits` significant digits (removes 0.1 + 0.2 noise).
pub fn sig_round(v: f64, digits: i32) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let e = v.abs().log10().floor() as i32;
    let p = digits - 1 - e;
    if p.abs() > 300 {
        return v;
    }
    let f = 10f64.powi(p.clamp(-300, 300));
    let r = (v * f).round() / f;
    if r.is_finite() { r } else { v }
}

fn trim_zeros(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// The decimals that show a tick step: `0.25` needs 2.
pub fn decimals_for_step(step: f64) -> usize {
    if step.partial_cmp(&0.0) != Some(Ordering::Greater) || !step.is_finite() {
        return 0;
    }
    let s = sig_round(step, 6);
    let mut d = 0usize;
    let mut v = s;
    while (v - v.round()).abs() > 1e-9 * v.abs().max(1.0) && d < 12 {
        v *= 10.0;
        d += 1;
    }
    d
}

const SI_PREFIXES: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y",
];

/// `v` as `mantissa` and a power of ten that is a multiple of `multiple`.
fn split_exponent(v: f64, multiple: i32) -> (f64, i32) {
    if v == 0.0 {
        return (0.0, 0);
    }
    let e = v.abs().log10().floor() as i32;
    let e = e.div_euclid(multiple) * multiple;
    let m = v / 10f64.powi(e);
    // A mantissa rounded up to the next power (9.9996 -> 10.000).
    if sig_round(m, 6).abs() >= 10f64.powi(multiple) {
        (m / 10f64.powi(multiple), e + multiple)
    } else {
        (m, e)
    }
}

/// A number in `format`; `step` (the tick step, 0: unknown) sets the
/// decimals of plain numbers.
pub fn format_number(v: f64, format: NumberFormat, step: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let v = sig_round(v, 12);
    if v == 0.0 {
        return "0".into();
    }
    match format {
        NumberFormat::Auto => {
            let a = v.abs();
            if a >= 1e7 || a < 1e-4 {
                return format_number(v, NumberFormat::Scientific, step);
            }
            plain(v, step)
        }
        NumberFormat::Fixed => plain(v, step),
        NumberFormat::Percent => {
            let s = if step > 0.0 {
                decimals_for_step(step * 100.0)
            } else {
                0
            };
            format!("{}%", trim_zeros(format!("{:.*}", s.min(8), v * 100.0)))
        }
        NumberFormat::Scientific => {
            let (m, e) = split_exponent(v, 1);
            let m = trim_zeros(format!("{:.4}", sig_round(m, 6)));
            if e == 0 { m } else { format!("{m}e{e}") }
        }
        NumberFormat::Engineering => {
            let (m, e) = split_exponent(v, 3);
            let m = trim_zeros(format!("{:.3}", sig_round(m, 6)));
            if e == 0 { m } else { format!("{m}e{e}") }
        }
        NumberFormat::SI => {
            let (m, e) = split_exponent(v, 3);
            let idx = (e / 3 + 8) as isize;
            let m = trim_zeros(format!("{:.3}", sig_round(m, 6)));
            if (0..SI_PREFIXES.len() as isize).contains(&idx) {
                format!("{m}{}", SI_PREFIXES[idx as usize])
            } else if e == 0 {
                m
            } else {
                format!("{m}e{e}")
            }
        }
    }
}

fn plain(v: f64, step: f64) -> String {
    let d = if step > 0.0 {
        decimals_for_step(step)
    } else {
        6
    };
    let s = format!("{:.*}", d.min(15), v);
    let s = if step > 0.0 { s } else { trim_zeros(s) };
    if s == "-0" { "0".into() } else { s }
}

/// A number formatted with a `Marks.Format` (`%.2f`, `%d`, `0.00`,
/// `#,##0`); with feature `i18n` in the locale's separators.
pub fn format_value(v: f64, format: &str) -> String {
    #[cfg(feature = "i18n")]
    {
        ccl::i18n::localize_number(invariant_format_value(v, format))
    }
    #[cfg(not(feature = "i18n"))]
    {
        invariant_format_value(v, format)
    }
}

pub(crate) fn tick_text(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        format!("{:.2}", v)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn invariant_format_value(v: f64, format: &str) -> String {
    if format.is_empty() {
        return tick_text(v);
    }
    if let Some(spec) = format.strip_prefix('%') {
        let (prec, kind) = spec.split_at(spec.len().saturating_sub(1));
        let prec: usize = prec.trim_start_matches('.').parse().unwrap_or(6);
        return match kind {
            "d" => format!("{}", v.round() as i64),
            "g" => tick_text(v),
            "e" => format!("{v:.prec$e}"),
            _ => format!("{v:.prec$}"),
        };
    }
    // Delphi's FormatFloat: decimals from the zeros after the point,
    // thousands with `,`.
    let decimals = format.split_once('.').map_or(0, |(_, d)| {
        d.chars().filter(|c| *c == '0' || *c == '#').count()
    });
    let text = format!("{:.*}", decimals, v.abs());
    let text = if format.contains(',') {
        let (int, frac) = text
            .split_once('.')
            .map_or((text.as_str(), None), |(i, f)| (i, Some(f)));
        let mut grouped = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(c);
        }
        match frac {
            Some(f) => format!("{grouped}.{f}"),
            None => grouped,
        }
    } else {
        text
    };
    if v < 0.0 { format!("-{text}") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_for_0_to_12_are_2_5_apart() {
        assert_eq!(ticks(0.0, 12.0, 5), vec![0.0, 2.5, 5.0, 7.5, 10.0, 12.5]);
    }

    #[test]
    fn linear_ticks_are_nice_and_inside() {
        let t = linear_ticks(0.0, 10.0, 5);
        assert_eq!(t.major, vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        assert_eq!(t.minor.len(), 15);
        let t = linear_ticks(0.13, 0.57, 5);
        assert!(t.major.iter().all(|v| *v >= 0.13 && *v <= 0.57));
        assert_eq!(t.major, vec![0.2, 0.3, 0.4, 0.5]);
        let t = linear_ticks(-1234.0, 5678.0, 6);
        assert!(
            t.major
                .windows(2)
                .all(|w| ((w[1] - w[0]) - t.step).abs() < 1e-9)
        );
        assert!(t.major.len() >= 3 && t.major.len() <= 12, "{:?}", t.major);
    }

    #[test]
    fn log_ticks_are_decades_with_minor_marks() {
        let t = log_ticks(1.0, 1000.0, 5);
        assert_eq!(t.major, vec![1.0, 10.0, 100.0, 1000.0]);
        assert_eq!(t.minor.len(), 8 * 3);
        assert_eq!(t.minor[0], 2.0);
        // A very wide range thins the decades.
        let w = log_ticks(1e-12, 1e12, 5);
        assert!(w.major.len() <= 8 && w.minor.is_empty(), "{:?}", w.major);
    }

    #[test]
    fn non_finite_ranges_give_one_tick() {
        assert_eq!(time_ticks(0.0, f64::INFINITY, 5).major.len(), 1);
        assert_eq!(time_ticks(f64::NAN, 1.0, 5).major.len(), 1);
    }

    #[test]
    fn time_ticks_follow_the_calendar() {
        let lo = days_from_civil(2024, 1, 1);
        let t = time_ticks(lo, lo + 365.0, 12);
        assert_eq!(t.time_format, Some("yyyy-mm"));
        assert_eq!(t.major.len(), 12, "{:?}", t.major);
        assert_eq!(format_date_time(t.major[1], "yyyy-mm-dd"), "2024-02-01");
        let t = time_ticks(lo, lo + 0.25, 6);
        assert_eq!(t.time_format, Some("dd hh:nn"));
        let t = time_ticks(lo, lo + 365.0 * 30.0, 8);
        assert_eq!(t.time_format, Some("yyyy"));
        assert_eq!(days_from_civil(1899, 12, 30), 0.0);
        assert_eq!(
            date_parts(days_from_civil(2024, 2, 29) + 0.5),
            (2024, 2, 29, 12, 0, 0)
        );
    }

    #[test]
    fn transforms_map_both_ways() {
        let log = Transform::new(1.0, 1000.0, ScaleKind::Log, false);
        assert!((log.frac(10.0) - 1.0 / 3.0).abs() < 1e-12);
        assert!((log.value(2.0 / 3.0) - 100.0).abs() < 1e-9);
        let inv = Transform::new(0.0, 10.0, ScaleKind::Linear, true);
        assert_eq!(inv.frac(10.0), 0.0);
        assert!((inv.value(0.25) - 7.5).abs() < 1e-9);
        let rev = Transform::new(10.0, 0.0, ScaleKind::Linear, false);
        assert!((rev.frac(2.5) - 0.75).abs() < 1e-12);
    }

    #[test]
    fn numbers_format_in_scientific_engineering_and_si() {
        assert_eq!(
            format_number(0.0012, NumberFormat::Scientific, 0.0),
            "1.2e-3"
        );
        assert_eq!(
            format_number(12345.0, NumberFormat::Scientific, 0.0),
            "1.2345e4"
        );
        assert_eq!(
            format_number(0.0123, NumberFormat::Engineering, 0.0),
            "12.3e-3"
        );
        assert_eq!(format_number(15000.0, NumberFormat::SI, 0.0), "15k");
        assert_eq!(format_number(0.0000047, NumberFormat::SI, 0.0), "4.7µ");
        assert_eq!(format_number(2.5e9, NumberFormat::SI, 0.0), "2.5G");
        assert_eq!(format_number(0.3, NumberFormat::Percent, 0.1), "30%");
        assert_eq!(format_number(0.1 + 0.2, NumberFormat::Fixed, 0.1), "0.3");
        assert_eq!(format_number(2.0, NumberFormat::Fixed, 0.5), "2.0");
        assert_eq!(format_number(1e-9, NumberFormat::Auto, 0.0), "1e-9");
        assert_eq!(format_number(1234.5, NumberFormat::Auto, 0.5), "1234.5");
        assert_eq!(format_number(999.9996, NumberFormat::SI, 0.0), "1k");
        assert_eq!(decimals_for_step(0.25), 2);
        assert_eq!(decimals_for_step(5.0), 0);
    }

    #[test]
    fn number_formats_keep_their_original_output() {
        assert_eq!(format_value(1234.5, "#,##0.00"), "1,234.50");
        assert_eq!(format_value(-2.0, "%.1f"), "-2.0");
        assert_eq!(format_value(3.7, "%d"), "4");
        assert_eq!(
            format_date_time(45292.5, "yyyy-mm-dd hh:nn"),
            "2024-01-01 12:00"
        );
    }
}
