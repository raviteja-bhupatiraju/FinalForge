//! Numbers, sizes and dates the way the IDE's language writes them.
//!
//! `ccl::i18n::format_settings()` holds the separators and date patterns
//! (the OS's, or the language's when Options > Language sets one); these
//! helpers are for IDE code that shows numbers, sizes and dates; the features have not all adopted them
//! yet, and `date_time` shows UTC.  With the English language the output is what the
//! IDE always showed.

use ccl::datetime::{Date, DateTime, Time};
use ccl::i18n::format_settings;

/// `1234567` -> `1,234,567` / `1.234.567` / `1 234 567`.
pub fn integer(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let f = format_settings();
    let sep = f.thousand_separator;
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0
            && (digits.len() - i).is_multiple_of(3)
            && let Some(s) = sep
        {
            out.push(s);
        }
        out.push(c);
    }
    if neg { format!("-{out}") } else { out }
}

/// `1234.5` with 2 decimals -> `1,234.50` / `1.234,50`.
pub fn decimal(v: f64, decimals: usize) -> String {
    let pattern = if decimals == 0 {
        "#,##0".to_string()
    } else {
        format!("#,##0.{}", "0".repeat(decimals))
    };
    format_settings().format_float(&pattern, v)
}

/// A byte count: `1.5 MB`, with the language's decimal separator.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{} {}", integer(n as i64), UNITS[0])
    } else {
        format!("{} {}", decimal(v, 1), UNITS[u])
    }
}

/// A date in the language's short pattern (`2026-10-26`, `26.10.2026`, `10/26/2026`).
pub fn date(year: i32, month: u32, day: u32) -> String {
    Date::new(year, month, day)
        .map(|d| format_settings().format_date(d))
        .unwrap_or_default()
}

/// Seconds since 1970-01-01 UTC as a date and time (`26.10.2026 14:03:09`).
pub fn date_time(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs = unix_secs.rem_euclid(86_400) as u32;
    let d = Date::from_days(days);
    let Some(t) = Time::new(secs / 3600, secs % 3600 / 60, secs % 60) else {
        return String::new();
    };
    let f = format_settings();
    format!("{} {}", f.format_date(d), f.format_time(t))
}

/// The same instant as [`date_time`] for a [`DateTime`].
pub fn date_time_of(dt: DateTime) -> String {
    let f = format_settings();
    format!("{} {}", f.format_date(dt.date), f.format_time(dt.time))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::i18n::{FormatSettings, set_format_settings};

    #[test]
    fn number_date_and_size_formatting_follow_the_active_format_settings() {
        set_format_settings(FormatSettings::invariant());
        assert_eq!(integer(1_234_567), "1,234,567");
        assert_eq!(integer(-12), "-12");
        assert_eq!(decimal(1234.5, 2), "1,234.50");
        assert_eq!(bytes(1536 * 1024), "1.5 MB");
        assert_eq!(date(2026, 10, 26), "2026-10-26");
        assert!(
            date_time(0).starts_with("1970-01-01 00"),
            "{}",
            date_time(0)
        );
        let de = FormatSettings::for_culture("de").expect("German data is shipped");
        set_format_settings(de);
        assert_eq!(integer(1_234_567), "1.234.567");
        assert_eq!(decimal(1234.5, 2), "1.234,50");
        assert_eq!(bytes(1536 * 1024), "1,5 MB");
        assert_eq!(date(2026, 10, 26), "26.10.2026");
        set_format_settings(FormatSettings::invariant());
    }
}
