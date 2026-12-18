//! `FormatSettings` (Delphi's `TFormatSettings`, .NET's `CultureInfo`
//! number and date formats): decimal and thousands separators, date and
//! time patterns, month and day names, the first day of the week and the
//! currency, read from the OS locale (Win32 `GetLocaleInfoEx`; glibc
//! `nl_langinfo_l` on Linux, which follows `LC_ALL`/`LC_*`/`LANG`) or made
//! for a culture CCL ships data for (`en`, `de`, `fr`, `es`).
//!
//! The controls that show numbers and dates (NumberBox, DateEdit,
//! MonthCalendar, `Field.DisplayFormat`, chart marks) format with the
//! invariant pattern language (`#,##0.00`, `dd/mm/yyyy`) and then
//! [`localize_number`](FormatSettings::localize_number) maps `.` and `,`
//! to this culture's separators; input goes the other way through
//! [`delocalize_number`](FormatSettings::delocalize_number).  Date and time
//! patterns use Delphi's letters (`d`, `m`, `yyyy`, `h`, `nn`, `ss`,
//! `ampm`); OS patterns are converted to them.
//!
//! [`FormatSettings::invariant`] is what CCL does without the feature
//! (`.` decimals, `,` thousands, ISO dates, English names, Monday first),
//! so a program that never asks for the OS locale (and the headless
//! widgetset) keeps its old output.

use crate::datetime::{Date, DateTime, Time};

/// How numbers, dates and times are written in a culture.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatSettings {
    /// The culture these come from (`de-DE`; empty: invariant).
    pub culture: String,
    pub decimal_separator: char,
    /// `None`: digits are not grouped.
    pub thousand_separator: Option<char>,
    /// `$`, `€`.
    pub currency_string: String,
    /// Where the currency goes: 0 `$1`, 1 `1$`, 2 `$ 1`, 3 `1 $` (Delphi's
    /// `CurrencyFormat`).
    pub currency_format: u8,
    pub currency_decimals: u8,
    /// Delphi pattern letters: `dd.mm.yyyy`, `m/d/yyyy`, `yyyy-mm-dd`.
    pub short_date_format: String,
    pub long_date_format: String,
    pub short_time_format: String,
    pub long_time_format: String,
    pub date_separator: char,
    pub time_separator: char,
    pub time_am_string: String,
    pub time_pm_string: String,
    /// January first.
    pub long_month_names: [String; 12],
    pub short_month_names: [String; 12],
    /// Sunday first (as `Date::weekday`).
    pub long_day_names: [String; 7],
    pub short_day_names: [String; 7],
    /// 0 Sunday, 1 Monday.
    pub first_day_of_week: u8,
    pub list_separator: char,
}

impl Default for FormatSettings {
    fn default() -> Self {
        FormatSettings::invariant()
    }
}

fn names<const N: usize>(list: &str) -> [String; N] {
    let v: Vec<String> = list.split('|').map(str::to_string).collect();
    std::array::from_fn(|i| v.get(i).cloned().unwrap_or_default())
}

/// The data CCL ships per culture: (language, decimal, thousands, currency,
/// currency format, short date, long date, short time, long time, months,
/// short months, days, short days, first day, list separator).
type CultureData = (
    &'static str,
    char,
    Option<char>,
    &'static str,
    u8,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u8,
    char,
);

const CULTURES: &[CultureData] = &[
    (
        "en",
        '.',
        Some(','),
        "$",
        0,
        "m/d/yyyy",
        "dddd, mmmm d, yyyy",
        "h:nn ampm",
        "h:nn:ss ampm",
        "January|February|March|April|May|June|July|August|September|October|November|December",
        "Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec",
        "Sunday|Monday|Tuesday|Wednesday|Thursday|Friday|Saturday",
        "Sun|Mon|Tue|Wed|Thu|Fri|Sat",
        0,
        ',',
    ),
    (
        "de",
        ',',
        Some('.'),
        "€",
        3,
        "dd.mm.yyyy",
        "dddd, d. mmmm yyyy",
        "hh:nn",
        "hh:nn:ss",
        "Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
        "Jan|Feb|Mär|Apr|Mai|Jun|Jul|Aug|Sep|Okt|Nov|Dez",
        "Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag",
        "So|Mo|Di|Mi|Do|Fr|Sa",
        1,
        ';',
    ),
    (
        "fr",
        ',',
        Some('\u{a0}'),
        "€",
        3,
        "dd/mm/yyyy",
        "dddd d mmmm yyyy",
        "hh:nn",
        "hh:nn:ss",
        "janvier|février|mars|avril|mai|juin|juillet|août|septembre|octobre|novembre|décembre",
        "janv.|févr.|mars|avr.|mai|juin|juil.|août|sept.|oct.|nov.|déc.",
        "dimanche|lundi|mardi|mercredi|jeudi|vendredi|samedi",
        "dim.|lun.|mar.|mer.|jeu.|ven.|sam.",
        1,
        ';',
    ),
    (
        "es",
        ',',
        Some('.'),
        "€",
        3,
        "dd/mm/yyyy",
        "dddd, d 'de' mmmm 'de' yyyy",
        "h:nn",
        "h:nn:ss",
        "enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|octubre|noviembre|diciembre",
        "ene|feb|mar|abr|may|jun|jul|ago|sept|oct|nov|dic",
        "domingo|lunes|martes|miércoles|jueves|viernes|sábado",
        "dom|lun|mar|mié|jue|vie|sáb",
        1,
        ';',
    ),
];

/// The language part of a culture name (`de-AT` -> `de`), lower case.
pub fn language_of(culture: &str) -> String {
    culture
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

impl FormatSettings {
    /// What CCL does without `i18n`: `.` decimals, `,` thousands, ISO
    /// dates (`yyyy-mm-dd`), 24-hour times, English names, Monday first.
    pub fn invariant() -> FormatSettings {
        let en = &CULTURES[0];
        FormatSettings {
            culture: String::new(),
            decimal_separator: '.',
            thousand_separator: Some(','),
            currency_string: "$".into(),
            currency_format: 0,
            currency_decimals: 2,
            short_date_format: "yyyy-mm-dd".into(),
            long_date_format: "dddd, mmmm d, yyyy".into(),
            short_time_format: "hh:nn".into(),
            long_time_format: "hh:nn:ss".into(),
            date_separator: '-',
            time_separator: ':',
            time_am_string: "AM".into(),
            time_pm_string: "PM".into(),
            long_month_names: names(en.9),
            short_month_names: names(en.10),
            long_day_names: names(en.11),
            short_day_names: names(en.12),
            first_day_of_week: 1,
            list_separator: ',',
        }
    }

    /// The settings of a culture CCL ships data for (`en`, `de`, `fr`,
    /// `es`, with any region: `de-AT`); `None` for others (use
    /// [`FormatSettings::from_os`] or build one).
    pub fn for_culture(culture: &str) -> Option<FormatSettings> {
        let lang = language_of(culture);
        let d = CULTURES.iter().find(|c| c.0 == lang)?;
        let mut f = FormatSettings {
            culture: culture.to_string(),
            decimal_separator: d.1,
            thousand_separator: d.2,
            currency_string: d.3.into(),
            currency_format: d.4,
            currency_decimals: 2,
            short_date_format: d.5.into(),
            long_date_format: d.6.into(),
            short_time_format: d.7.into(),
            long_time_format: d.8.into(),
            date_separator: d
                .5
                .chars()
                .find(|c| !c.is_ascii_alphabetic())
                .unwrap_or('/'),
            time_separator: ':',
            time_am_string: "AM".into(),
            time_pm_string: "PM".into(),
            long_month_names: names(d.9),
            short_month_names: names(d.10),
            long_day_names: names(d.11),
            short_day_names: names(d.12),
            first_day_of_week: d.13,
            list_separator: d.14,
        };
        // Regions that differ from the language's first one.
        let region = culture
            .split(['-', '_'])
            .nth(1)
            .unwrap_or("")
            .to_ascii_uppercase();
        match (lang.as_str(), region.as_str()) {
            ("en", "GB" | "IE" | "AU" | "NZ") => {
                f.short_date_format = "dd/mm/yyyy".into();
                f.long_date_format = "d mmmm yyyy".into();
                f.short_time_format = "hh:nn".into();
                f.long_time_format = "hh:nn:ss".into();
                f.first_day_of_week = 1;
                f.date_separator = '/';
                if region == "GB" {
                    f.currency_string = "£".into();
                }
            }
            ("de", "CH") => {
                f.thousand_separator = Some('\'');
                f.decimal_separator = '.';
                f.currency_string = "CHF".into();
                f.currency_format = 2;
            }
            ("es", "MX" | "US") => {
                f.decimal_separator = '.';
                f.thousand_separator = Some(',');
                f.currency_string = "$".into();
                f.currency_format = 0;
            }
            _ => {}
        }
        Some(f)
    }

    /// The user's settings from the OS (Win32 `GetLocaleInfoEx`; glibc
    /// `nl_langinfo_l` for `LC_ALL`/`LC_*`/`LANG`), else the shipped data
    /// for the OS culture, else invariant.
    pub fn from_os() -> FormatSettings {
        os_format_settings().unwrap_or_else(|| {
            FormatSettings::for_culture(&os_culture()).unwrap_or_else(FormatSettings::invariant)
        })
    }

    /// Maps the separators of a number written in the invariant style
    /// (`1,234.5`, `$1,234.50`, `12.5%`) to this culture's (`1.234,5`).
    /// Only `.` and `,` next to a digit are separators; other text stays.
    pub fn localize_number(&self, invariant: &str) -> String {
        if self.decimal_separator == '.' && self.thousand_separator == Some(',') {
            return invariant.to_string();
        }
        let chars: Vec<char> = invariant.chars().collect();
        let mut out = String::with_capacity(invariant.len());
        for (i, c) in chars.iter().enumerate() {
            let near_digit = i.checked_sub(1).is_some_and(|p| chars[p].is_ascii_digit())
                || chars.get(i + 1).is_some_and(char::is_ascii_digit);
            match c {
                '.' if near_digit => out.push(self.decimal_separator),
                ',' if near_digit => {
                    if let Some(t) = self.thousand_separator {
                        out.push(t);
                    }
                }
                c => out.push(*c),
            }
        }
        out
    }

    /// A number typed in this culture's style as invariant text that
    /// `str::parse` reads: thousands separators dropped, the decimal
    /// separator made a `.` (`1.234,5` -> `1234.5`).
    pub fn delocalize_number(&self, text: &str) -> String {
        let t = text.trim();
        let dec = self.decimal_separator;
        let th = self.thousand_separator.filter(|t| *t != dec);
        let spaced = th.is_some_and(|x| x == '\u{a0}' || x == '\u{202f}' || x == ' ');
        let mut out = String::with_capacity(t.len());
        for c in t.chars() {
            // A no-break space separator typed as a plain space.
            if Some(c) == th || (spaced && matches!(c, ' ' | '\u{a0}' | '\u{202f}')) {
                continue;
            }
            out.push(if c == dec { '.' } else { c });
        }
        out
    }

    /// `FormatFloat` with this culture's separators (`#,##0.00`).
    pub fn format_float(&self, pattern: &str, v: f64) -> String {
        self.localize_number(&crate::i18n::locale::invariant_format_float(pattern, v))
    }

    /// Parses a number typed in this culture (`1.234,5`).
    pub fn parse_float(&self, text: &str) -> Option<f64> {
        self.delocalize_number(text).parse().ok()
    }

    /// A currency amount (`1.234,50 €`, `$1,234.50`).
    pub fn format_currency(&self, v: f64) -> String {
        let pattern = format!("#,##0.{}", "0".repeat(self.currency_decimals as usize));
        let n = self.format_float(&pattern, v.abs());
        let c = &self.currency_string;
        let s = match self.currency_format {
            1 => format!("{n}{c}"),
            2 => format!("{c} {n}"),
            3 => format!("{n} {c}"),
            _ => format!("{c}{n}"),
        };
        if v < 0.0 { format!("-{s}") } else { s }
    }

    /// The month's name (1-based), long or short.
    pub fn month_name(&self, month: u32, short: bool) -> &str {
        let i = (month.clamp(1, 12) - 1) as usize;
        if short {
            &self.short_month_names[i]
        } else {
            &self.long_month_names[i]
        }
    }

    /// The weekday's name (0 Sunday), long or short.
    pub fn day_name(&self, weekday: u32, short: bool) -> &str {
        let i = (weekday % 7) as usize;
        if short {
            &self.short_day_names[i]
        } else {
            &self.long_day_names[i]
        }
    }

    /// Whether the day comes before the month in the short date pattern.
    pub fn day_first(&self) -> bool {
        let f = self.short_date_format.to_ascii_lowercase();
        match (f.find('d'), f.find('m')) {
            (Some(d), Some(m)) => d < m,
            _ => false,
        }
    }

    /// `FormatDateTime` with this culture's month and day names (Delphi
    /// pattern letters).
    pub fn format_date_time(&self, pattern: &str, dt: DateTime) -> String {
        // Names go in as quoted text, the rest as it is.
        let chars: Vec<char> = pattern.chars().collect();
        let mut p = String::with_capacity(pattern.len());
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\'' || c == '"' {
                let end = chars[i + 1..]
                    .iter()
                    .position(|x| *x == c)
                    .map_or(chars.len(), |e| i + 1 + e);
                p.extend(&chars[i..(end + 1).min(chars.len())]);
                i = end + 1;
                continue;
            }
            let run = chars[i..]
                .iter()
                .take_while(|x| x.eq_ignore_ascii_case(&c))
                .count();
            let name = match c.to_ascii_lowercase() {
                'm' if run >= 3 => Some(self.month_name(dt.date.month, run == 3)),
                'd' if run >= 3 => Some(self.day_name(dt.date.weekday(), run == 3)),
                _ => None,
            };
            match name {
                Some(n) => {
                    p.push('"');
                    p.push_str(&n.replace('"', ""));
                    p.push('"');
                }
                None => p.extend(&chars[i..i + run]),
            }
            i += run;
        }
        let s = crate::datetime::format(&p, dt);
        if pattern.to_ascii_lowercase().contains("ampm") {
            s.replace("AM", &self.time_am_string)
                .replace("PM", &self.time_pm_string)
        } else {
            s
        }
    }

    /// `DateToStr`.
    pub fn format_date(&self, d: Date) -> String {
        self.format_date_time(&self.short_date_format, DateTime::new(d, Time::default()))
    }

    /// `DateToStr` with the long pattern.
    pub fn format_long_date(&self, d: Date) -> String {
        self.format_date_time(&self.long_date_format, DateTime::new(d, Time::default()))
    }

    /// `TimeToStr`.
    pub fn format_time(&self, t: Time) -> String {
        self.format_date_time(&self.long_time_format, DateTime::new(Date::default(), t))
    }

    /// `StrToDate`: a date typed in this culture's day order (ISO dates
    /// always read).
    pub fn parse_date(&self, text: &str) -> Option<Date> {
        crate::datetime::parse(text, self.day_first()).map(|d| d.date)
    }
}

/// Delphi's `FormatFloat` in the invariant style (the pattern language of
/// [`crate::db`]'s `DisplayFormat`): `0`/`#` digits, `.`, `,` thousands,
/// `%`, `;` sections, quoted text.
pub fn invariant_format_float(format: &str, v: f64) -> String {
    let sections: Vec<&str> = format.split(';').collect();
    let (fmt, v, sign) = match (sections.len(), v) {
        (n, v) if n >= 3 && v == 0.0 => (sections[2], v, ""),
        (n, v) if n >= 2 && v < 0.0 => (sections[1], -v, ""),
        (_, v) if v < 0.0 => (sections[0], -v, "-"),
        (_, v) => (sections[0], v, ""),
    };
    let (Some(first), Some(last)) = (fmt.find(['0', '#']), fmt.rfind(['0', '#', '.', ','])) else {
        return fmt.to_string();
    };
    let (prefix, pattern, suffix) = (&fmt[..first], &fmt[first..=last], &fmt[last + 1..]);
    let v = if fmt.contains('%') { v * 100.0 } else { v };
    let (int_pat, frac_pat) = pattern.split_once('.').unwrap_or((pattern, ""));
    let max_dec = frac_pat.chars().filter(|c| matches!(c, '0' | '#')).count();
    let min_dec = frac_pat.chars().take_while(|c| *c == '0').count();
    let min_int = int_pat.chars().filter(|c| *c == '0').count();
    let s = format!("{v:.max_dec$}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut frac = frac.to_string();
    while frac.len() > min_dec && frac.ends_with('0') {
        frac.pop();
    }
    let mut int = int.trim_start_matches('0').to_string();
    while int.len() < min_int {
        int.insert(0, '0');
    }
    if int_pat.contains(',') {
        let n = int.len();
        let mut g = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (n - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        int = g;
    }
    let strip = |s: &str| s.replace(['\'', '"'], "");
    let mut out = format!("{sign}{}{int}", strip(prefix));
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out.push_str(&strip(suffix));
    out
}

/// A Windows date/time pattern (`dd.MM.yyyy`, `h:mm:ss tt`) in Delphi's
/// letters (`dd.mm.yyyy`, `h:nn:ss ampm`).
pub fn from_windows_pattern(p: &str) -> String {
    let chars: Vec<char> = p.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = chars[i..].iter().take_while(|x| **x == c).count();
        match c {
            '\'' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|x| *x == '\'')
                    .map_or(chars.len(), |e| i + 1 + e);
                out.push('\'');
                out.extend(&chars[i + 1..end.min(chars.len())]);
                out.push('\'');
                i = end + 1;
                continue;
            }
            'M' => out.push_str(&"m".repeat(run)),
            'm' => out.push_str(&"n".repeat(run.min(2))),
            'H' | 'h' => out.push_str(&"h".repeat(run.min(2))),
            't' => out.push_str("ampm"),
            'g' => {}
            'y' | 'd' | 's' => out.push_str(&c.to_string().repeat(run)),
            _ => out.push_str(&c.to_string().repeat(run)),
        }
        i += run;
    }
    out.trim().to_string()
}

/// A C `strftime` pattern (`%d.%m.%Y`, `%I:%M:%S %p`) in Delphi's letters.
pub fn from_strftime_pattern(p: &str) -> String {
    let mut out = String::new();
    let mut it = p.chars().peekable();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        // Flags such as `%-d` and `%Ex`.
        let mut n = it.next().unwrap_or('%');
        while matches!(n, '-' | '_' | '0' | '^' | '#' | 'E' | 'O') {
            n = it.next().unwrap_or('%');
        }
        out.push_str(match n {
            'd' => "dd",
            'e' => "d",
            'm' => "mm",
            'Y' => "yyyy",
            'y' => "yy",
            'H' | 'I' => "hh",
            'k' | 'l' => "h",
            'M' => "nn",
            'S' => "ss",
            'p' | 'P' => "ampm",
            'b' | 'h' => "mmm",
            'B' => "mmmm",
            'a' => "ddd",
            'A' => "dddd",
            'D' => "mm/dd/yy",
            'F' => "yyyy-mm-dd",
            'T' => "hh:nn:ss",
            'R' => "hh:nn",
            'r' => "hh:nn:ss ampm",
            '%' => "%",
            'n' => " ",
            't' => " ",
            _ => "",
        });
    }
    out.trim().to_string()
}

/// The OS culture for formats (`de-DE`; empty when unknown): Win32
/// `GetUserDefaultLocaleName`, else `LC_ALL`/`LC_NUMERIC`/`LANG`.
pub fn os_culture() -> String {
    #[cfg(windows)]
    if let Some(n) = win::user_locale_name() {
        return n;
    }
    env_culture(&["LC_ALL", "LC_NUMERIC", "LC_TIME", "LANG"])
}

/// The OS language of the user interface (`de-DE`): Win32
/// `GetUserDefaultUILanguage`, else `LC_ALL`/`LC_MESSAGES`/`LANGUAGE`/`LANG`.
pub fn os_ui_culture() -> String {
    #[cfg(windows)]
    if let Some(n) = win::ui_language_name() {
        return n;
    }
    env_culture(&["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"])
}

/// `de_DE.UTF-8` (the first set variable of `vars`) as `de-DE`.
fn env_culture(vars: &[&str]) -> String {
    for v in vars {
        if let Ok(s) = std::env::var(v) {
            let s = s
                .split(':')
                .next()
                .unwrap_or("")
                .split(['.', '@'])
                .next()
                .unwrap_or("")
                .replace('_', "-");
            if !s.is_empty() && s != "C" && s != "POSIX" {
                return s;
            }
        }
    }
    String::new()
}

/// The OS settings, when the OS can be asked.
pub fn os_format_settings() -> Option<FormatSettings> {
    #[cfg(windows)]
    {
        win::format_settings()
    }
    #[cfg(all(unix, target_env = "gnu"))]
    {
        glibc::format_settings()
    }
    #[cfg(not(any(windows, all(unix, target_env = "gnu"))))]
    {
        None
    }
}

#[cfg(windows)]
mod win {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocaleInfoEx(name: *const u16, lctype: u32, data: *mut u16, len: i32) -> i32;
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
        fn GetUserDefaultUILanguage() -> u16;
        fn LCIDToLocaleName(lcid: u32, name: *mut u16, len: i32, flags: u32) -> i32;
    }

    fn info(lctype: u32) -> Option<String> {
        let mut buf = [0u16; 128];
        // SAFETY: a null name is LOCALE_NAME_USER_DEFAULT; the buffer and its
        // length match.
        let n = unsafe {
            GetLocaleInfoEx(std::ptr::null(), lctype, buf.as_mut_ptr(), buf.len() as i32)
        };
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }

    pub fn user_locale_name() -> Option<String> {
        let mut buf = [0u16; 85];
        // SAFETY: the buffer and its length match.
        let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }

    pub fn ui_language_name() -> Option<String> {
        let mut buf = [0u16; 85];
        // SAFETY: plain calls; the buffer and its length match.
        let n = unsafe {
            LCIDToLocaleName(
                GetUserDefaultUILanguage() as u32,
                buf.as_mut_ptr(),
                buf.len() as i32,
                0,
            )
        };
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }

    const LOCALE_SLIST: u32 = 0x0C;
    const LOCALE_SDECIMAL: u32 = 0x0E;
    const LOCALE_STHOUSAND: u32 = 0x0F;
    const LOCALE_SCURRENCY: u32 = 0x14;
    const LOCALE_ICURRDIGITS: u32 = 0x19;
    const LOCALE_ICURRENCY: u32 = 0x1B;
    const LOCALE_SDATE: u32 = 0x1D;
    const LOCALE_STIME: u32 = 0x1E;
    const LOCALE_SSHORTDATE: u32 = 0x1F;
    const LOCALE_SLONGDATE: u32 = 0x20;
    const LOCALE_S1159: u32 = 0x28;
    const LOCALE_S2359: u32 = 0x29;
    const LOCALE_SDAYNAME1: u32 = 0x2A;
    const LOCALE_SABBREVDAYNAME1: u32 = 0x31;
    const LOCALE_SMONTHNAME1: u32 = 0x38;
    const LOCALE_SABBREVMONTHNAME1: u32 = 0x44;
    const LOCALE_SSHORTTIME: u32 = 0x79;
    const LOCALE_STIMEFORMAT: u32 = 0x1003;
    const LOCALE_IFIRSTDAYOFWEEK: u32 = 0x100C;

    pub fn format_settings() -> Option<FormatSettings> {
        let culture = user_locale_name()?;
        let mut f = FormatSettings::for_culture(&culture).unwrap_or_else(FormatSettings::invariant);
        f.culture = culture;
        let ch = |t: u32| info(t).and_then(|s| s.chars().next());
        if let Some(c) = ch(LOCALE_SDECIMAL) {
            f.decimal_separator = c;
        }
        f.thousand_separator = ch(LOCALE_STHOUSAND);
        if let Some(c) = ch(LOCALE_SLIST) {
            f.list_separator = c;
        }
        if let Some(s) = info(LOCALE_SCURRENCY) {
            f.currency_string = s;
        }
        if let Some(n) = info(LOCALE_ICURRENCY).and_then(|s| s.parse().ok()) {
            f.currency_format = n;
        }
        if let Some(n) = info(LOCALE_ICURRDIGITS).and_then(|s| s.parse().ok()) {
            f.currency_decimals = n;
        }
        if let Some(c) = ch(LOCALE_SDATE) {
            f.date_separator = c;
        }
        if let Some(c) = ch(LOCALE_STIME) {
            f.time_separator = c;
        }
        if let Some(s) = info(LOCALE_SSHORTDATE) {
            f.short_date_format = from_windows_pattern(&s);
        }
        if let Some(s) = info(LOCALE_SLONGDATE) {
            f.long_date_format = from_windows_pattern(&s);
        }
        if let Some(s) = info(LOCALE_SSHORTTIME) {
            f.short_time_format = from_windows_pattern(&s);
        }
        if let Some(s) = info(LOCALE_STIMEFORMAT) {
            f.long_time_format = from_windows_pattern(&s);
        }
        if let Some(s) = info(LOCALE_S1159) {
            f.time_am_string = s;
        }
        if let Some(s) = info(LOCALE_S2359) {
            f.time_pm_string = s;
        }
        for m in 0..12u32 {
            if let Some(s) = info(LOCALE_SMONTHNAME1 + m) {
                f.long_month_names[m as usize] = s;
            }
            if let Some(s) = info(LOCALE_SABBREVMONTHNAME1 + m) {
                f.short_month_names[m as usize] = s;
            }
        }
        // Windows counts Monday first; CCL Sunday first.
        for d in 0..7u32 {
            let i = ((d + 1) % 7) as usize;
            if let Some(s) = info(LOCALE_SDAYNAME1 + d) {
                f.long_day_names[i] = s;
            }
            if let Some(s) = info(LOCALE_SABBREVDAYNAME1 + d) {
                f.short_day_names[i] = s;
            }
        }
        if let Some(n) = info(LOCALE_IFIRSTDAYOFWEEK).and_then(|s| s.parse::<u8>().ok()) {
            f.first_day_of_week = (n + 1) % 7;
        }
        Some(f)
    }
}

#[cfg(all(unix, target_env = "gnu"))]
mod glibc {
    use super::*;
    use std::ffi::{CStr, c_char, c_int, c_void};

    unsafe extern "C" {
        fn newlocale(mask: c_int, locale: *const c_char, base: *mut c_void) -> *mut c_void;
        fn freelocale(loc: *mut c_void);
        fn nl_langinfo_l(item: c_int, loc: *mut c_void) -> *const c_char;
    }

    /// `LC_ALL_MASK` (every category but `LC_ALL` itself).
    const LC_ALL_MASK: c_int = 0x1FBF;
    const RADIXCHAR: c_int = 0x10000;
    const THOUSEP: c_int = 0x10001;
    const ABDAY_1: c_int = 0x20000;
    const DAY_1: c_int = 0x20007;
    const ABMON_1: c_int = 0x2000E;
    const MON_1: c_int = 0x2001A;
    const AM_STR: c_int = 0x20026;
    const PM_STR: c_int = 0x20027;
    const D_FMT: c_int = 0x20029;
    const T_FMT: c_int = 0x2002A;
    const CRNCYSTR: c_int = 0x4000F;

    pub fn format_settings() -> Option<FormatSettings> {
        let culture = os_culture();
        if culture.is_empty() {
            return None;
        }
        // SAFETY: "" is the environment's locale; a null base makes a new one.
        let loc = unsafe { newlocale(LC_ALL_MASK, c"".as_ptr(), std::ptr::null_mut()) };
        if loc.is_null() {
            return None;
        }
        let get = |item: c_int| -> String {
            // SAFETY: `loc` is live; glibc returns a static string.
            let p = unsafe { nl_langinfo_l(item, loc) };
            if p.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            }
        };
        let mut f = FormatSettings::for_culture(&culture).unwrap_or_else(FormatSettings::invariant);
        f.culture = culture;
        if let Some(c) = get(RADIXCHAR).chars().next() {
            f.decimal_separator = c;
        }
        f.thousand_separator = get(THOUSEP).chars().next();
        let d = get(D_FMT);
        if !d.is_empty() {
            f.short_date_format = from_strftime_pattern(&d);
            f.date_separator = f
                .short_date_format
                .chars()
                .find(|c| !c.is_ascii_alphabetic())
                .unwrap_or('/');
        }
        let t = get(T_FMT);
        if !t.is_empty() {
            f.long_time_format = from_strftime_pattern(&t);
            f.short_time_format = f.long_time_format.replace(":ss", "");
        }
        for (s, item) in [
            (&mut f.time_am_string, AM_STR),
            (&mut f.time_pm_string, PM_STR),
        ] {
            let v = get(item);
            if !v.is_empty() {
                *s = v;
            }
        }
        for m in 0..12 {
            let (l, s) = (get(MON_1 + m), get(ABMON_1 + m));
            if !l.is_empty() {
                f.long_month_names[m as usize] = l;
            }
            if !s.is_empty() {
                f.short_month_names[m as usize] = s;
            }
        }
        for d in 0..7 {
            let (l, s) = (get(DAY_1 + d), get(ABDAY_1 + d));
            if !l.is_empty() {
                f.long_day_names[d as usize] = l;
            }
            if !s.is_empty() {
                f.short_day_names[d as usize] = s;
            }
        }
        let cur = get(CRNCYSTR);
        if let Some(pos) = cur.chars().next() {
            let sym: String = cur.chars().skip(1).collect();
            if !sym.is_empty() {
                f.currency_string = sym;
                f.currency_format = if pos == '+' { 3 } else { 0 };
            }
        }
        // SAFETY: made above, freed once.
        unsafe { freelocale(loc) };
        Some(f)
    }
}
